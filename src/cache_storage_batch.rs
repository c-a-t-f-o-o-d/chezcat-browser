use super::*;

impl Operation {
    pub fn put(request: Request, response: Response) -> Self {
        Self { action: Action::Put, request, response: Some(response), options: None }
    }

    pub fn delete(request: Request, options: Option<Options>) -> Self {
        Self { action: Action::Delete, request, response: None, options }
    }
}

impl Bucket {
    /// Apply changes to a private ordered list. Only the final swap publishes
    /// the new contents and byte total. Results are internal immutable pairs.
    pub fn batch(&mut self, cache: &Cache, operations: Vec<Operation>, work: &mut Work)
        -> Result<Vec<Rc<Pair>>>
    {
        if operations.len() > self.limits.batch { return Err(Error::Limit); }
        let index = self.locate(cache, work)?;
        let list = &self.lists[index];
        let mut bytes = list.bytes;
        let other = self.usage(work)?.checked_sub(bytes).ok_or(Error::InvalidState)?;
        work.charge(list.entries.len())?;
        let mut staged = list.entries.clone();
        let mut added: Vec<Rc<Pair>> = Vec::new();
        let mut results = Vec::new();
        for op in operations {
            work.charge(1)?;
            let deleting = matches!(op.action, Action::Delete);
            if deleting && op.response.is_some() { return Err(Error::Type); }
            op.request.validate(self.limits, !deleting, work)?;
            let options = op.options.unwrap_or_default();
            if deleting && !options.ignore_method && op.request.method != "GET" { continue; }
            for pair in &added {
                if query::matches(pair, &op.request, options, work)? { return Err(Error::InvalidState); }
            }
            let incoming = if deleting {
                None
            } else {
                if op.options.is_some() { return Err(Error::Type); }
                let response = op.response.ok_or(Error::Type)?;
                response.validate(self.limits, false, work)?;
                Some(response)
            };
            let mut kept = Vec::new();
            for pair in staged {
                if query::matches(&pair, &op.request, options, work)? {
                    bytes = bytes.checked_sub(pair.size()?).ok_or(Error::InvalidState)?;
                    if deleting { results.push(pair); }
                } else {
                    kept.push(pair);
                }
            }
            if let Some(response) = incoming {
                let pair = Rc::new(Pair { request: op.request, response });
                let size = pair.size()?;
                if size > self.limits.record_bytes || kept.len() >= self.limits.entries {
                    return Err(Error::Limit);
                }
                bytes = sum(bytes, size)?;
                if sum(other, bytes)? > self.limits.quota { return Err(Error::QuotaExceeded); }
                kept.push(pair.clone());
                added.push(pair.clone());
                results.push(pair);
            }
            staged = kept;
        }
        work.charge(1)?;
        self.lists[index].entries = staged;
        self.lists[index].bytes = bytes;
        Ok(results)
    }

    pub fn put(&mut self, cache: &Cache, request: Request, response: Response, work: &mut Work)
        -> Result<()>
    {
        self.batch(cache, vec![Operation::put(request, response)], work).map(|_| ())
    }

    pub fn delete(&mut self, cache: &Cache, request: Request, options: Options, work: &mut Work)
        -> Result<bool>
    {
        if request.method != "GET" && !options.ignore_method {
            self.locate(cache, work)?;
            return Ok(false);
        }
        let result = self.batch(cache, vec![Operation::delete(request, Some(options))], work)?;
        Ok(!result.is_empty())
    }

    pub fn add(&mut self, cache: &Cache, request: Request, from_worker: bool,
        fetch: &mut impl Fetch, work: &mut Work) -> Result<()>
    {
        self.add_all(cache, vec![request], from_worker, fetch, work)
    }

    pub fn add_all(&mut self, cache: &Cache, requests: Vec<Request>, from_worker: bool,
        fetch: &mut impl Fetch, work: &mut Work) -> Result<()>
    {
        self.locate(cache, work)?;
        if requests.len() > self.limits.batch { return Err(Error::Limit); }
        for request in &requests { request.validate(self.limits, true, work)?; }
        let mut tickets = Vec::new();
        let result = (|| {
            for request in &requests {
                work.charge(1)?;
                tickets.push(fetch.start(request, from_worker)?);
            }
            let mut operations = Vec::new();
            for (request, ticket) in requests.into_iter().zip(&mut tickets) {
                work.charge(1)?;
                let response = fetch.finish(ticket)?;
                response.validate(self.limits, true, work)?;
                operations.push(Operation::put(request, response));
            }
            self.batch(cache, operations, work).map(|_| ())
        })();
        if result.is_err() {
            for ticket in tickets { fetch.abort(ticket); }
        }
        result
    }
}
