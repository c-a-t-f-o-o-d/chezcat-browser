use super::{Bindings, Budget, Error, Kind, Result, Value};

pub(super) enum Test {
    Any, Kind(Kind), Star, Target(String), Name(String, String),
}

pub(super) enum Expr {
    Root, Context, Constant(Value), Variable((String, String)),
    Select(usize, String, Test, Vec<usize>),
    Call(String, Vec<usize>),
    Binary(String, usize, usize),
}

fn start(c: char) -> bool {
    matches!(c, 'A'..='Z' | 'a'..='z' | '_' | '\u{c0}'..='\u{d6}' | '\u{d8}'..='\u{f6}'
        | '\u{f8}'..='\u{2ff}' | '\u{370}'..='\u{37d}' | '\u{37f}'..='\u{1fff}'
        | '\u{200c}'..='\u{200d}' | '\u{2070}'..='\u{218f}' | '\u{2c00}'..='\u{2fef}'
        | '\u{3001}'..='\u{d7ff}' | '\u{f900}'..='\u{fdcf}' | '\u{fdf0}'..='\u{fffd}'
        | '\u{10000}'..='\u{effff}')
}

fn name_len(s: &str) -> usize {
    s.char_indices().take_while(|&(i, c)| start(c) || (i != 0 && matches!(c,
        '-' | '.' | '0'..='9' | '\u{b7}' | '\u{300}'..='\u{36f}' | '\u{203f}'..='\u{2040}')))
        .map(|(_, c)| c.len_utf8()).sum()
}

fn tokens<'a>(mut s: &'a str, budget: &mut Budget<'_>) -> Result<(Vec<&'a str>, Vec<usize>)> {
    let mut words = Vec::new();
    let mut end = Vec::new();
    let mut open = Vec::new();
    loop {
        budget.spend(1)?;
        s = s.trim_start_matches([' ', '\t', '\n', '\r']);
        let Some(c) = s.chars().next() else { break };
        let len = if matches!(c, '\'' | '"') {
            s[1..].find(c).ok_or(Error::Syntax)? + 2
        } else if start(c) {
            let mut n = name_len(s);
            if s[n..].starts_with(':') && !s[n..].starts_with("::") {
                n += 1;
                let len = if s[n..].starts_with('*') { 1 } else { name_len(&s[n..]) };
                if len == 0 { return Err(Error::Syntax); }
                n += len;
            }
            n
        } else if c.is_ascii_digit() || (c == '.' && s.as_bytes().get(1).is_some_and(u8::is_ascii_digit)) {
            let mut n = s.bytes().take_while(u8::is_ascii_digit).count();
            if s[n..].starts_with('.') {
                n += 1;
                n += s[n..].bytes().take_while(u8::is_ascii_digit).count();
            }
            n
        } else if ["//", "::", "..", "!=", "<=", ">="].iter().any(|t| s.starts_with(t)) {
            2
        } else if "/@[](),$|+-=<>*.".contains(c) {
            1
        } else {
            return Err(Error::Syntax);
        };
        let word = &s[..len];
        let i = words.len();
        end.push(i);
        match word {
            "(" | "[" => {
                open.push((i, word));
                budget.depth(open.len())?;
            }
            ")" | "]" => {
                let (j, opening) = open.pop().ok_or(Error::Syntax)?;
                if (opening == "(") != (word == ")") { return Err(Error::Syntax); }
                end[j] = i;
            }
            _ => {}
        }
        words.push(word);
        s = &s[len..];
    }
    if !open.is_empty() { return Err(Error::Syntax); }
    Ok((words, end))
}

fn test(words: &[&str], env: &Bindings, budget: &mut Budget<'_>) -> Result<Test> {
    Ok(match words {
        ["*"] => Test::Star,
        ["node", "(", ")"] => Test::Any,
        ["text", "(", ")"] => Test::Kind(Kind::Text),
        ["comment", "(", ")"] => Test::Kind(Kind::Comment),
        ["processing-instruction", "(", ")"] => Test::Kind(Kind::Instruction),
        ["processing-instruction", "(", s, ")"] if s.starts_with(['\'', '"']) => {
            Test::Target(s[1..s.len()-1].into())
        }
        [s] if s.chars().next().is_some_and(start) => {
            let (uri, local) = env.expand(s, budget)?;
            Test::Name(uri, local)
        }
        _ => return Err(Error::Syntax),
    })
}

fn arity(name: &str, n: usize) -> bool {
    match name {
        "position" | "last" | "true" | "false" => n == 0,
        "string" | "number" | "name" | "local-name" | "namespace-uri"
        | "string-length" | "normalize-space" => n <= 1,
        "id" | "count" | "boolean" | "not" | "lang" | "sum" | "floor" | "ceiling" | "round" => n == 1,
        "starts-with" | "contains" | "substring-before" | "substring-after" => n == 2,
        "substring" => n == 2 || n == 3,
        "translate" => n == 3,
        "concat" => n >= 2,
        _ => false,
    }
}

// Work items describe token ranges. Child expressions are indices, including
// for deeply nested filters, so neither parsing nor destruction recurses.
pub(super) fn parse(s: &str, env: &Bindings, budget: &mut Budget<'_>) -> Result<Vec<Expr>> {
    let (t, end) = tokens(s, budget)?;
    let mut jobs = vec![(0usize, 0usize, t.len(), 0usize)];
    let mut code = vec![Expr::Context];
    while let Some((slot, lo, hi, depth)) = jobs.pop() {
        budget.depth(depth)?;
        if lo >= hi { return Err(Error::Syntax); }
        let mut split = None;
        let mut best = 100;
        let mut path = None;
        let mut operand = true;
        let mut i = lo;
        while i < hi {
            budget.spend(1)?;
            let op = t[i];
            let precedence = match op {
                "or" => 1, "and" => 2, "=" | "!=" => 3, "<" | ">" | "<=" | ">=" => 4,
                "+" | "-" => 5, "div" | "mod" | "*" => 6, "|" => 8, _ => 0,
            };
            if precedence != 0 && !operand {
                if precedence <= best {
                    split = Some(i);
                    best = precedence;
                }
                operand = true;
            } else {
                if matches!(op, "/" | "//") { path = Some(i); }
                operand = matches!(op, "/" | "//" | "::" | "@" | "$" | "-");
            }
            i = end[i] + 1;
        }
        let mut child = |a, b, code: &mut Vec<Expr>| {
            let id = code.len();
            code.push(Expr::Context);
            jobs.push((id, a, b, depth + 1));
            id
        };
        if t[lo] == "-" && best > 7 {
            let arg = child(lo + 1, hi, &mut code);
            code[slot] = Expr::Call("-".into(), vec![arg]);
            continue;
        }
        if let Some(i) = split {
            let a = child(lo, i, &mut code);
            let b = child(i + 1, hi, &mut code);
            code[slot] = Expr::Binary(t[i].into(), a, b);
            continue;
        }
        if hi == lo + 1 && t[lo] == "/" {
            code[slot] = Expr::Root;
            continue;
        }
        let mut base = code.len();
        let first = if let Some(i) = path {
            if i == lo {
                code.push(Expr::Root);
            } else {
                child(lo, i, &mut code);
                if t[i - 1] == "/" || t[i - 1] == "//" { return Err(Error::Syntax); }
            }
            if t[i] == "//" {
                code.push(Expr::Select(base, "descendant-or-self".into(), Test::Any, vec![]));
                base += 1;
            }
            i + 1
        } else {
            code.push(Expr::Context);
            lo
        };
        if first >= hi { return Err(Error::Syntax); }
        let mut cut = first;
        while cut < hi && t[cut] != "[" { cut = end[cut] + 1; }
        let mut filters = Vec::new();
        let mut j = cut;
        while j < hi {
            if t[j] != "[" { return Err(Error::Syntax); }
            filters.push(child(j + 1, end[j], &mut code));
            j = end[j] + 1;
        }
        let head = &t[first..cut];
        let Some(&word) = head.first() else { return Err(Error::Syntax) };
        let primary = match head {
            ["$", name] if name.chars().next().is_some_and(start) && !name.ends_with('*') => {
                Some(Expr::Variable(env.expand(name, budget)?))
            }
            ["(", .., ")"] if end[first] + 1 == cut => {
                if path.is_some() { return Err(Error::Syntax); }
                let id = child(first + 1, cut - 1, &mut code);
                code[slot] = if filters.is_empty() {
                    Expr::Call("()".into(), vec![id])
                } else {
                    Expr::Select(id, String::new(), Test::Any, filters)
                };
                continue;
            }
            [s] if s.starts_with(['\'', '"']) => Some(Expr::Constant(Value::String(s[1..s.len()-1].into()))),
            [s] if s.as_bytes()[0].is_ascii_digit() || (s.starts_with('.') && *s != "." && *s != "..") => {
                Some(Expr::Constant(Value::Number(s.parse().map_err(|_| Error::Syntax)?)))
            }
            [name, "(", .., ")"] if end[first + 1] + 1 == cut
                && !matches!(*name, "node" | "text" | "comment" | "processing-instruction") => {
                let mut args = Vec::new();
                let mut a = first + 2;
                let mut k = a;
                while k < cut - 1 {
                    if t[k] == "," {
                        args.push(child(a, k, &mut code));
                        a = k + 1;
                    }
                    k = end[k] + 1;
                }
                if a < cut - 1 || !args.is_empty() { args.push(child(a, cut - 1, &mut code)); }
                if !arity(name, args.len()) { return Err(Error::Function); }
                Some(Expr::Call((*name).into(), args))
            }
            _ => None,
        };
        if let Some(expr) = primary {
            if path.is_some() { return Err(Error::Syntax); }
            if filters.is_empty() {
                code[slot] = expr;
            } else {
                code[base] = expr;
                code[slot] = Expr::Select(base, String::new(), Test::Any, filters);
            }
            continue;
        }
        let (axis, check) = match head {
            ["."] | [".."] if filters.is_empty() => {
                (if word == "." { "self" } else { "parent" }, Test::Any)
            }
            ["@", rest @ ..] => ("attribute", test(rest, env, budget)?),
            [axis, "::", rest @ ..] => (*axis, test(rest, env, budget)?),
            _ => ("child", test(head, env, budget)?),
        };
        if !matches!(axis, "child" | "parent" | "self" | "ancestor" | "ancestor-or-self"
            | "attribute" | "namespace" | "descendant" | "descendant-or-self"
            | "following" | "following-sibling" | "preceding" | "preceding-sibling")
        {
            return Err(Error::Syntax);
        }
        code[slot] = Expr::Select(base, axis.into(), check, filters);
    }
    Ok(code)
}
