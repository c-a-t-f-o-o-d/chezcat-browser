use super::*;

impl Engine {
    fn tx_mut(&mut self, id: Id) -> Result<&mut Transaction> {
        self.transactions.get_mut(&id).ok_or(Error::InvalidState)
    }

    pub fn begin(&mut self, connection: Id, names: &[&str], mode: Mode, durability: Durability,
        work: &mut Work) -> Result<Id>
    {
        let c = self.connection(connection)?;
        if c.closing || c.closed || c.upgrade.is_some() { return Err(Error::InvalidState); }
        if mode == Mode::VersionChange { return Err(Error::Type); }
        if names.is_empty() { return Err(Error::InvalidAccess); }
        work.items(names.len())?;
        let mut scope = Scope::new();
        for &name in names {
            work.bytes(name.len())?;
            let (&id, def) = c.schema.iter().find(|(_, s)| s.name == name).ok_or(Error::NotFound)?;
            scope.insert(id, def.clone());
        }
        let id = self.reserve(1)?;
        self.transactions.insert(id, Transaction {
            connection, mode, durability, scope, state: State::Active, error: None,
            open: None, image: None, jobs: VecDeque::new(),
        });
        Ok(id)
    }

    pub fn cleanup(&mut self, id: Id) -> Result<()> {
        if self.dispatch.is_some() { return Err(Error::InvalidState); }
        let tx = self.tx_mut(id)?;
        if tx.state == State::Active { tx.state = State::Inactive; }
        Ok(())
    }

    pub fn commit(&mut self, id: Id) -> Result<()> {
        let tx = self.tx_mut(id)?;
        if tx.state != State::Active { return Err(Error::InvalidState); }
        tx.state = State::Committing;
        Ok(())
    }

    pub fn abort(&mut self, id: Id) -> Result<()> {
        if matches!(self.transaction(id)?.state, State::Committing | State::Finished) {
            return Err(Error::InvalidState);
        }
        self.rollback(id, None)
    }

    pub fn object_store(&self, tx: Id, name: &str) -> Result<Handle> {
        let t = self.transaction(tx)?;
        if t.state == State::Finished { return Err(Error::InvalidState); }
        let (&store, _) = t.scope.iter().find(|(_, s)| s.name == name).ok_or(Error::NotFound)?;
        Ok(Handle { tx, store, index: None })
    }

    pub fn schema(&self, h: Handle) -> Result<&Schema> { self.transaction(h.tx)?.check(h) }

    pub fn index(&self, h: Handle, name: &str) -> Result<Handle> {
        if self.transaction(h.tx)?.state == State::Finished || h.index.is_some() {
            return Err(Error::InvalidState);
        }
        let (&id, _) = self.schema(h)?.indexes.iter().find(|(_, i)| i.name == name)
            .ok_or(Error::NotFound)?;
        Ok(Handle { index: Some(id), ..h })
    }

    pub fn index_spec(&self, h: Handle) -> Result<&IndexSpec> {
        let id = h.index.ok_or(Error::InvalidAccess)?;
        self.schema(h)?.indexes.get(&id).ok_or(Error::InvalidState)
    }

    pub fn index_names(&self, h: Handle) -> Result<Vec<String>> {
        let mut names: Vec<_> = self.schema(h)?.indexes.values().map(|i| i.name.clone()).collect();
        names.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        Ok(names)
    }

    pub fn create_store(&mut self, tx: Id, name: String, path: Option<Path>, auto: bool,
        work: &mut Work) -> Result<Handle>
    {
        let t = self.transaction(tx)?;
        t.upgrade()?;
        if t.scope.values().any(|s| s.name == name) { return Err(Error::Constraint); }
        let schema = Schema::new(name, path, auto)?;
        work.bytes(schema.size()?)?;
        let store = self.reserve(1)?;
        let t = self.tx_mut(tx)?;
        t.scope.insert(store, schema.clone());
        t.jobs.push_back(Job::Create(store, schema));
        Ok(Handle { tx, store, index: None })
    }

    pub fn delete_store(&mut self, tx: Id, name: &str) -> Result<()> {
        self.transaction(tx)?.upgrade()?;
        let h = self.object_store(tx, name)?;
        self.reserve(1)?;
        let t = self.tx_mut(tx)?;
        t.scope.remove(&h.store);
        t.jobs.push_back(Job::Delete(h.store));
        Ok(())
    }

    pub fn create_index(&mut self, h: Handle, spec: IndexSpec, work: &mut Work) -> Result<Handle> {
        if h.index.is_some() { return Err(Error::InvalidAccess); }
        let schema = self.schema(h)?;
        self.transaction(h.tx)?.upgrade()?;
        schema.validate_index(&spec)?;
        work.bytes(spec.name.len())?;
        let id = self.reserve(1)?;
        let t = self.tx_mut(h.tx)?;
        let s = t.scope.get_mut(&h.store).ok_or(Error::InvalidState)?;
        s.indexes.insert(id, spec.clone());
        t.jobs.push_back(Job::Index(h.store, id, spec));
        Ok(Handle { index: Some(id), ..h })
    }

    pub fn delete_index(&mut self, h: Handle, name: &str) -> Result<()> {
        self.schema(h)?;
        self.transaction(h.tx)?.upgrade()?;
        let id = self.index(h, name)?.index.ok_or(Error::NotFound)?;
        self.reserve(1)?;
        let t = self.tx_mut(h.tx)?;
        t.scope.get_mut(&h.store).ok_or(Error::InvalidState)?.indexes.remove(&id);
        t.jobs.push_back(Job::DropIndex(h.store, id));
        Ok(())
    }

    pub fn rename(&mut self, h: Handle, name: String, work: &mut Work) -> Result<()> {
        let t = self.tx_mut(h.tx)?;
        if h.index.is_none() { t.check(h)?; }
        t.upgrade()?;
        let schema = t.check(h)?;
        work.bytes(name.len())?;
        if let Some(id) = h.index {
            if schema.indexes.iter().any(|(&i, spec)| i != id && spec.name == name) {
                return Err(Error::Constraint);
            }
            t.scope.get_mut(&h.store).and_then(|s| s.indexes.get_mut(&id))
                .ok_or(Error::InvalidState)?.name = name;
        } else {
            if t.scope.iter().any(|(&i, spec)| i != h.store && spec.name == name) {
                return Err(Error::Constraint);
            }
            t.scope.get_mut(&h.store).ok_or(Error::InvalidState)?.name = name;
        }
        Ok(())
    }

    pub fn submit(&mut self, h: Handle, mut operation: Operation, work: &mut Work) -> Result<Id> {
        let tx = self.transaction(h.tx)?;
        let schema = tx.check(h)?;
        tx.active()?;
        use Operation::*;
        if matches!(operation, Add(..) | Put(..) | Delete(_) | Clear) {
            if tx.mode == Mode::ReadOnly { return Err(Error::ReadOnly); }
            if h.index.is_some() { return Err(Error::InvalidAccess); }
        }
        work.charge(1)?;
        if let Add(key, v) | Put(key, v) = &mut operation {
            *key = schema.prepare(key.take(), v, work)?;
        }
        self.queue_request(h, operation)
    }

    pub(super) fn queue_request(&mut self, h: Handle, operation: Operation) -> Result<Id> {
        let id = self.reserve(1)?;
        self.tx_mut(h.tx)?.jobs.push_back(Job::Request(id, h, operation));
        self.requests.insert(id, Request { cursor_source: None, source: Some(h), transaction: Some(h.tx), outcome: None });
        Ok(id)
    }

    /// Retire queued or running work even when a commit was requested.
    pub fn cancel(&mut self, id: Id) -> Result<()> {
        if let Some(open) = self.opens.get(&id) {
            if open.upgrading {
                let tx = self.request(id)?.transaction.ok_or(Error::InvalidState)?;
                return self.rollback(tx, Some(Error::Cancelled));
            }
            self.opens.remove(&id);
            self.events.push_back(Event::Failure(id, Error::Cancelled));
            return Ok(());
        }
        if self.transaction(id)?.state == State::Finished { return Err(Error::InvalidState); }
        self.rollback(id, Some(Error::Cancelled))
    }

    pub fn close(&mut self, id: Id, force: bool) -> Result<()> {
        let c = self.connections.get_mut(&id).ok_or(Error::InvalidState)?;
        if c.closed { return Ok(()); }
        c.closing = true;
        if force {
            let active: Vec<_> = self.transactions.iter().filter(|(_, t)| {
                t.connection == id && t.state != State::Finished
            }).map(|(&tx, _)| tx).collect();
            for tx in active { self.rollback(tx, Some(Error::Abort))?; }
            self.events.push_back(Event::Close(id));
        }
        self.close_if_idle(id);
        Ok(())
    }

    fn close_if_idle(&mut self, id: Id) {
        if let Some(c) = self.connections.get_mut(&id) {
            if c.closing && !self.transactions.values().any(|t| {
                t.connection == id && t.state != State::Finished
            }) {
                c.closed = true;
            }
        }
    }

    fn rollback(&mut self, id: Id, error: Option<Error>) -> Result<()> {
        let tx = self.transactions.get_mut(&id).ok_or(Error::InvalidState)?;
        let connection = tx.connection;
        tx.state = State::Finished;
        tx.image = None;
        tx.error = error;
        if let Some(open) = tx.open {
            let c = self.connections.get_mut(&connection).ok_or(Error::InvalidState)?;
            c.version = self.databases.get(&c.database).map_or(0, |d| d.version);
            tx.scope = c.schema.clone();
            c.upgrade = None;
            c.closing = true;
            if let Some(r) = self.requests.get_mut(&open) {
                r.transaction = None;
                r.outcome = None;
            }
        }
        for job in tx.jobs.drain(..) {
            if let Job::Request(request, ..) | Job::Cursor(request, _) = job {
                self.events.push_back(Event::Failure(request, Error::Abort));
            }
        }
        self.events.push_back(Event::Abort(id));
        if let Some(open) = tx.open {
            self.opens.remove(&open);
            self.events.push_back(Event::Failure(open, Error::Abort));
        }
        self.close_if_idle(connection);
        Ok(())
    }

    fn publish(&mut self, id: Id, work: &mut Work) -> Result<()> {
        let tx = self.transactions.get_mut(&id).ok_or(Error::InvalidState)?;
        let connection = tx.connection;
        let c = self.connections.get_mut(&connection).ok_or(Error::InvalidState)?;
        let mut image = tx.image.take().ok_or(Error::InvalidState)?;
        if tx.mode != Mode::ReadOnly {
            if tx.open.is_some() { image.schema = tx.scope.clone(); }
            let mut total = image.size(&c.database)?;
            for (db, other) in &self.databases {
                work.charge(1)?;
                if db.storage_key == c.database.storage_key && db != &c.database {
                    total = sum(total, other.size(db)?)?;
                }
            }
            if total > self.quota { return Err(Error::QuotaExceeded); }
            work.charge(1)?;
            self.databases.insert(c.database.clone(), image);
        }
        tx.state = State::Finished;
        self.events.push_back(Event::Complete(id));
        if let Some(open) = tx.open {
            c.schema = tx.scope.clone();
            c.upgrade = None;
            self.opens.remove(&open);
            if let Some(request) = self.requests.get_mut(&open) { request.transaction = None; }
            self.events.push_back(if c.closing {
                Event::Failure(open, Error::Abort)
            } else { Event::Success(open) });
        }
        self.close_if_idle(connection);
        Ok(())
    }

    /// One writer or reader at a time per database. A waiting transaction
    /// takes its snapshot only after all earlier transactions have finished.
    fn runnable(&self, work: &mut Work) -> Result<Option<Id>> {
        let mut busy = BTreeSet::new();
        for (&id, tx) in &self.transactions {
            work.charge(1)?;
            if tx.state == State::Finished { continue; }
            let db = &self.connection(tx.connection)?.database;
            if busy.insert(db) && tx.state != State::Active { return Ok(Some(id)); }
        }
        Ok(None)
    }

    fn step(&mut self, id: Id, work: &mut Work) -> Result<()> {
        let tx = self.transactions.get_mut(&id).ok_or(Error::InvalidState)?;
        if tx.image.is_none() {
            let db = &self.connections.get(&tx.connection).ok_or(Error::InvalidState)?.database;
            let image = self.databases.get(db).ok_or(Error::InvalidState)?;
            work.bytes(image.size(db)?)?;
            tx.image = Some(image.clone());
        }
        let Some(job) = tx.jobs.pop_front() else {
            tx.state = State::Committing;
            if let Err(e) = self.publish(id, work) { self.rollback(id, Some(e))?; }
            return Ok(());
        };
        let image = tx.image.as_mut().ok_or(Error::InvalidState)?;
        let (request, result) = match job {
            Job::Request(request, h, op) => (request, image.execute(h, op, work)),
            Job::Cursor(request, movement) => {
                let cursor = self.cursors.get_mut(&request).ok_or(Error::InvalidState)?;
                (request, cursor.iterate(image, movement, work))
            }
            change => {
                if let Err(e) = image.change(change, work) { self.rollback(id, Some(e))?; }
                return Ok(());
            }
        };
        let fatal = tx.state == State::Committing || matches!(result, Err(Error::Cancelled));
        let event = self.complete_request(request, result);
        self.events.push_back(event);
        if let Event::Failure(_, error) = event {
            if fatal { self.rollback(id, Some(error))?; }
        }
        Ok(())
    }

    pub fn poll(&mut self, work: &mut Work) -> Result<Option<Event>> {
        if self.dispatch.is_some() { return Err(Error::InvalidState); }
        work.charge(1)?;
        loop {
            if let Some(event) = self.events.pop_front() {
                match event {
                    Event::Failure(id, e) => { self.complete_request(id, Err(e)); }
                    Event::Success(id) if self.request(id)?.source.is_none() => {
                        if let Reply::Connection(c) = self.request(id)?.result()? {
                            if self.connection(*c)?.closed {
                                self.events.push_front(Event::Failure(id, Error::Abort));
                                continue;
                            }
                        }
                    }
                    _ => {}
                }
                if let Event::Success(id) | Event::Failure(id, _) = event {
                    if let Some(tx) = self.request(id)?.transaction {
                        let t = self.tx_mut(tx)?;
                        if t.state == State::Inactive { t.state = State::Active; }
                    }
                }
                self.dispatch = Some(event);
                return Ok(Some(event));
            }
            work.charge(1)?;
            if let Some(event) = self.open_step(work)? {
                self.dispatch = Some(event);
                return Ok(Some(event));
            }
            let Some(id) = self.runnable(work)? else { return Ok(None) };
            self.step(id, work)?;
        }
    }

    pub fn respond(&mut self, response: Dispatch) -> Result<()> {
        let event = self.dispatch.take().ok_or(Error::InvalidState)?;
        let tx = match event {
            Event::Upgrade { transaction, .. } => Some(transaction),
            Event::Success(id) | Event::Failure(id, _) => self.request(id)?.transaction,
            _ => None,
        };
        if let Some(id) = tx {
            let t = self.tx_mut(id)?;
            if t.state == State::Active {
                t.state = State::Inactive;
                if response == Dispatch::Threw {
                    self.rollback(id, Some(Error::Abort))?;
                } else if let Event::Failure(_, error) = event {
                    if response != Dispatch::PreventDefault { self.rollback(id, Some(error))?; }
                }
            }
        }
        Ok(())
    }
}

impl Image {
    fn change(&mut self, job: Job, work: &mut Work) -> Result<()> {
        work.charge(1)?;
        match job {
            Job::Create(id, schema) => {
                self.schema.insert(id, schema);
                self.stores.insert(id, Rc::new(Store::new()));
            }
            Job::Delete(id) => {
                self.schema.remove(&id);
                self.stores.remove(&id);
            }
            Job::Index(store, id, spec) => {
                let data = self.stores.get_mut(&store).ok_or(Error::InvalidState)?;
                Rc::make_mut(data).create_index(id, &spec, work)?;
                self.schema.get_mut(&store).ok_or(Error::InvalidState)?.indexes.insert(id, spec);
            }
            Job::DropIndex(store, id) => {
                let data = self.stores.get_mut(&store).ok_or(Error::InvalidState)?;
                Rc::make_mut(data).drop_index(id, work)?;
                self.schema.get_mut(&store).ok_or(Error::InvalidState)?.indexes.remove(&id);
            }
            Job::Request(..) | Job::Cursor(..) => return Err(Error::InvalidState),
        }
        Ok(())
    }

    fn execute(&mut self, h: Handle, op: Operation, work: &mut Work) -> Result<Reply> {
        use Operation::*;
        let data = self.stores.get_mut(&h.store).ok_or(Error::InvalidState)?;
        let schema = self.schema.get(&h.store).ok_or(Error::InvalidState)?;
        work.charge(1)?;
        match op {
            Add(..) | Put(..) => {
                let add = matches!(op, Add(..));
                let (Add(k, v) | Put(k, v)) = op else { return Err(Error::InvalidState) };
                Rc::make_mut(data).write(schema, k, v, add, work).map(Reply::Key)
            }
            Delete(_) | Clear => {
                let range = if let Delete(r) = op { r } else { Range::all() };
                Rc::make_mut(data).delete(&range, work)?;
                Ok(Reply::Undefined)
            }
            Get(_) | GetKey(_) => {
                let keys = matches!(op, GetKey(_));
                let (Get(r) | GetKey(r)) = op else { return Err(Error::InvalidState) };
                let projection = if keys { Projection::Key } else { Projection::Value };
                match data.select(h.index, &r, Direction::Next, projection, 1, work)?.pop() {
                    Some(Item::Key(k)) => Ok(Reply::Key(k)),
                    Some(Item::Value(v)) => Ok(Reply::Value(v)),
                    _ => Ok(Reply::Undefined),
                }
            }
            All(r, dir, projection, count) => {
                data.select(h.index, &r, dir, projection, count, work).map(Reply::List)
            }
            Count(r) => data.count(h.index, &r, work).map(Reply::Count),
        }
    }
}
