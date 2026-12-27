use super::*;

fn token(bytes: &[u8]) -> bool {
    !bytes.is_empty() && bytes.iter().all(|b| {
        b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_\x60|~".contains(b)
    })
}

fn header_size(headers: &Headers) -> Result<usize> {
    headers.iter().try_fold(0, |total, (name, value)| {
        sum(total, sum(8, sum(name.len(), value.len())?)?)
    })
}

fn check_headers(headers: &Headers, limits: Limits, work: &mut Work) -> Result<usize> {
    if headers.len() > limits.headers { return Err(Error::Limit); }
    let size = header_size(headers)?;
    if size > limits.record_bytes { return Err(Error::Limit); }
    work.charge(size)?;
    for (name, value) in headers {
        if !token(name.as_bytes()) || value.iter().any(|&b| b == 127 || (b < 32 && b != 9)) {
            return Err(Error::Type);
        }
    }
    Ok(size)
}

impl Request {
    pub(super) fn size(&self) -> Result<usize> {
        sum(sum(self.url.len(), self.method.len())?, header_size(&self.headers)?)
    }

    pub(super) fn validate(&self, limits: Limits, write: bool, work: &mut Work) -> Result<()> {
        let size = check_headers(&self.headers, limits, work)?;
        let bytes = sum(self.url.len(), self.method.len())?;
        if sum(size, bytes)? > limits.record_bytes { return Err(Error::Limit); }
        work.charge(sum(1, bytes)?)?;
        if !token(self.method.as_bytes()) || self.url.bytes().any(|b| b <= 32 || b == 127) {
            return Err(Error::Type);
        }
        let (scheme, rest) = self.url.split_once(':').ok_or(Error::Type)?;
        if !scheme.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
            || !scheme.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"+.-".contains(&b))
        {
            return Err(Error::Type);
        }
        if matches!(scheme, "http" | "https") {
            let host = rest.strip_prefix("//").and_then(|s| s.split(['/', '?', '#']).next())
                .ok_or(Error::Type)?;
            if host.is_empty() || host.contains(['@', '\\']) { return Err(Error::Type); }
        } else if write {
            return Err(Error::Type);
        }
        if write && self.method != "GET" { return Err(Error::Type); }
        Ok(())
    }
}

fn fields(headers: &Headers) -> impl Iterator<Item = &[u8]> {
    headers.iter().filter(|(name, _)| name.eq_ignore_ascii_case("vary"))
        .flat_map(|(_, value)| value.split(|&b| b == b','))
        .map(|s| s.trim_ascii()).filter(|s| !s.is_empty())
}

impl Response {
    pub(super) fn validate(&self, limits: Limits, adding: bool, work: &mut Work) -> Result<()> {
        if self.status == 206 || (adding && (!(200..=299).contains(&self.status)
            || !matches!(self.kind, Kind::Basic | Kind::Cors)))
        {
            return Err(Error::Type);
        }
        check_headers(&self.headers, limits, work)?;
        for name in fields(&self.headers) {
            work.charge(1)?;
            if name == b"*" || !token(name) { return Err(Error::Type); }
        }
        match &self.body {
            Body::Locked | Body::Disturbed => Err(Error::Type),
            Body::Aborted => Err(Error::Abort),
            Body::Failed => Err(Error::Body),
            Body::Bytes(b) if b.len() > limits.record_bytes => Err(Error::Limit),
            Body::Bytes(b) => work.charge(b.len()),
            Body::None => Ok(()),
        }
    }

    fn copy_for_read(&self, allowed: &mut impl FnMut(&Response) -> bool, work: &mut Work)
        -> Result<Self>
    {
        if self.kind == Kind::Opaque && !allowed(self) { return Err(Error::Type); }
        if matches!(self.kind, Kind::Opaque | Kind::OpaqueRedirect) {
            return Ok(Self { kind: self.kind, status: 0, headers: Vec::new(), body: Body::None });
        }
        work.charge(header_size(&self.headers)?)?;
        let body = if let Body::Bytes(data) = &self.body {
            let mut copy = Vec::new();
            copy.try_reserve_exact(data.len()).map_err(|_| Error::Limit)?;
            for chunk in data.chunks(4096) {
                work.charge(chunk.len())?;
                copy.extend_from_slice(chunk);
            }
            Body::Bytes(copy)
        } else { Body::None };
        Ok(Self { status: self.status, kind: self.kind, headers: self.headers.clone(), body })
    }
}

impl Pair {
    pub(super) fn size(&self) -> Result<usize> {
        let bytes = match &self.response.body { Body::Bytes(data) => data.len(), _ => 0 };
        sum(32, sum(self.request.size()?, sum(header_size(&self.response.headers)?, bytes)?)?)
    }
}

fn combined(headers: &Headers, field: &[u8], work: &mut Work) -> Result<Option<Vec<u8>>> {
    let mut result = None;
    for (name, value) in headers {
        work.charge(sum(1, name.len())?)?;
        if name.as_bytes().eq_ignore_ascii_case(field) {
            work.charge(value.len())?;
            if let Some(bytes) = &mut result {
                Vec::extend_from_slice(bytes, b", ");
            }
            result.get_or_insert_with(Vec::new).extend_from_slice(value);
        }
    }
    Ok(result)
}

fn comparable(url: &str, ignore_search: bool) -> &str {
    let url = url.split_once('#').map_or(url, |(part, _)| part);
    if ignore_search { url.split_once('?').map_or(url, |(part, _)| part) } else { url }
}

// Replacements and duplicate detection use the existing response's Vary.
pub(super) fn matches(pair: &Pair, query: &Request, options: Options, work: &mut Work) -> Result<bool> {
    let cached = &pair.request;
    work.charge(sum(1, sum(query.url.len(), cached.url.len())?)?)?;
    if !options.ignore_method && (cached.method != "GET" || query.method != "GET") {
        return Ok(false);
    }
    if comparable(&cached.url, options.ignore_search) != comparable(&query.url, options.ignore_search) {
        return Ok(false);
    }
    if !options.ignore_vary {
        work.charge(header_size(&pair.response.headers)?)?;
        for field in fields(&pair.response.headers) {
            if field == b"*" || combined(&query.headers, field, work)?
                != combined(&cached.headers, field, work)?
            {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

impl Bucket {
    fn query(&self, cache: &Cache, request: Option<&Request>, options: Options, work: &mut Work,
        mut visit: impl FnMut(&Pair, &mut Work) -> Result<()>) -> Result<()>
    {
        let list = &self.lists[self.locate(cache, work)?];
        if let Some(q) = request {
            q.validate(self.limits, false, work)?;
            if !options.ignore_method && q.method != "GET" { return Ok(()); }
        }
        for pair in &list.entries {
            work.charge(1)?;
            if let Some(q) = request {
                if !matches(pair, q, options, work)? { continue; }
            }
            visit(pair, work)?;
        }
        Ok(())
    }

    pub fn keys(&self, cache: &Cache, request: Option<&Request>, options: Options, work: &mut Work)
        -> Result<Vec<Request>>
    {
        let mut out = Vec::new();
        self.query(cache, request, options, work, |pair, work| {
            work.charge(pair.request.size()?)?;
            out.push(pair.request.clone());
            Ok(())
        })?;
        Ok(out)
    }

    pub fn match_all(&self, cache: &Cache, request: Option<&Request>, options: Options,
        mut allowed: impl FnMut(&Response) -> bool, work: &mut Work) -> Result<Vec<Response>>
    {
        let mut out = Vec::new();
        self.query(cache, request, options, work, |pair, work| {
            out.push(pair.response.copy_for_read(&mut allowed, work)?);
            Ok(())
        })?;
        Ok(out)
    }

    pub fn match_one(&self, cache: &Cache, request: &Request, options: Options,
        allowed: impl FnMut(&Response) -> bool, work: &mut Work) -> Result<Option<Response>>
    {
        Ok(self.match_all(cache, Some(request), options, allowed, work)?.into_iter().next())
    }

    pub fn find(&self, name: Option<&str>, request: &Request, options: Options,
        mut allowed: impl FnMut(&Response) -> bool, work: &mut Work) -> Result<Option<Response>>
    {
        if let Some(name) = name {
            let Some(i) = self.named(name, work)? else { return Ok(None) };
            return self.match_one(&self.lists[i].token, request, options, allowed, work);
        }
        work.charge(1)?;
        for list in &self.lists {
            work.charge(1)?;
            if list.name.is_none() { continue; }
            let found = self.match_one(&list.token, request, options, &mut allowed, work)?;
            if found.is_some() { return Ok(found); }
        }
        Ok(None)
    }
}
