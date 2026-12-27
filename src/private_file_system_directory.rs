use super::*;

pub struct Iteration {
    directory: Handle,
    seen: BTreeSet<String>,
    done: bool,
}

impl Bucket {
    // Accept one literal component. No host parsing, decoding or case folding.
    fn validate_name(&self, name: &str, work: &mut Work) -> Result<()> {
        if name.len() > self.limits.name_bytes { return Err(Error::Limit); }
        work.charge(sum(1, name.len())?)?;
        if matches!(name, "" | "." | "..") || name.contains(['/', '\\', '\0', ':']) {
            return Err(Error::Type);
        }
        Ok(())
    }

    fn child_handle(&self, parent: &Handle, name: &str, kind: Kind, work: &mut Work) -> Result<Handle> {
        let bytes = sum(parent.path_bytes()?, name.len())?;
        if parent.path.len() > self.limits.depth || bytes > self.limits.path_bytes {
            return Err(Error::Limit);
        }
        work.charge(sum(1, bytes)?)?;
        let mut path = parent.path.clone();
        path.push(name.into());
        Ok(Handle { root: self.root.clone(), path, kind })
    }

    fn children_mut(&mut self, id: Id) -> Result<&mut Children> {
        match self.entries.get_mut(&id) {
            Some(Entry::Directory(children)) => Ok(children),
            _ => Err(Error::NotFound),
        }
    }

    pub fn child(&mut self, parent: &Handle, name: &str, kind: Kind, create: bool,
        work: &mut Work) -> Result<Handle>
    {
        self.validate_name(name, work)?;
        let id = self.locate(parent, Kind::Directory, work)?;
        work.check(if create { Access::RequestReadWrite } else { Access::QueryRead })?;
        if let Some(child) = self.children(id)?.get(name) {
            if self.entries.get(child).map(Entry::kind) != Some(kind) {
                return Err(Error::TypeMismatch);
            }
            return self.child_handle(parent, name, kind, work);
        }
        if !create { return Err(Error::NotFound); }
        if self.entries.len() >= self.limits.entries { return Err(Error::Limit); }
        let handle = self.child_handle(parent, name, kind, work)?;
        let child = self.next.checked_add(1).ok_or(Error::Limit)?;
        let entry = match kind {
            Kind::Directory => Entry::Directory(Children::new()),
            Kind::File => Entry::File(File {
                bytes: Vec::new(), modified_ms: work.modified_ms, lock: Rc::new(Cell::new(Lock::Open)),
            }),
        };
        self.children_mut(id)?.insert(name.into(), child);
        self.entries.insert(child, entry);
        self.next = child;
        Ok(handle)
    }

    pub fn iterate(&self, directory: &Handle, work: &mut Work) -> Result<Iteration> {
        self.owns(&directory.root)?;
        if directory.kind != Kind::Directory { return Err(Error::TypeMismatch); }
        work.charge(sum(1, directory.path_bytes()?)?)?;
        Ok(Iteration { directory: directory.clone(), seen: BTreeSet::new(), done: false })
    }

    pub fn next_child(&self, iter: &mut Iteration, work: &mut Work) -> Result<Option<Handle>> {
        self.owns(&iter.directory.root)?;
        if iter.done { return Ok(None); }
        let parent = self.locate(&iter.directory, Kind::Directory, work)?;
        work.check(Access::QueryRead)?;
        for (name, id) in self.children(parent)? {
            work.charge(sum(1, name.len())?)?;
            if iter.seen.contains(name) { continue; }
            if iter.seen.len() >= self.limits.seen_names { return Err(Error::Limit); }
            let kind = self.entries.get(id).ok_or(Error::NotFound)?.kind();
            let child = self.child_handle(&iter.directory, name, kind, work)?;
            iter.seen.insert(name.clone());
            return Ok(Some(child));
        }
        iter.done = true;
        Ok(None)
    }

    // Check the entire subtree before mutating its parent. For a move, depth
    // and length refer to the proposed location of each descendant.
    fn subtree(&self, start: Id, depth: usize, bytes: usize, work: &mut Work)
        -> Result<(Vec<Id>, usize)>
    {
        let mut pending = vec![(start, depth, bytes)];
        let mut ids = Vec::new();
        let mut used = 0;
        while let Some((id, depth, bytes)) = pending.pop() {
            work.charge(1)?;
            if depth > self.limits.depth || bytes > self.limits.path_bytes {
                return Err(Error::Limit);
            }
            match self.entries.get(&id).ok_or(Error::NotFound)? {
                Entry::File(file) => {
                    if file.lock.get() != Lock::Open { return Err(Error::NoModificationAllowed); }
                    used = sum(used, file.bytes.len())?;
                }
                Entry::Directory(children) => {
                    for (name, &child) in children {
                        work.charge(1)?;
                        pending.push((child, sum(depth, 1)?, sum(bytes, name.len())?));
                    }
                }
            }
            ids.push(id);
        }
        Ok((ids, used))
    }

    pub fn remove(&mut self, parent: &Handle, name: &str, recursive: bool, work: &mut Work)
        -> Result<()>
    {
        self.validate_name(name, work)?;
        let id = self.locate(parent, Kind::Directory, work)?;
        work.check(Access::RequestReadWrite)?;
        let child = *self.children(id)?.get(name).ok_or(Error::NotFound)?;
        if !recursive && matches!(self.entries.get(&child), Some(Entry::Directory(c)) if !c.is_empty()) {
            return Err(Error::InvalidModification);
        }
        let (ids, bytes) = self.subtree(child, 0, 0, work)?;
        let used = self.used.checked_sub(bytes).ok_or(Error::InvalidState)?;
        work.charge(ids.len())?;
        self.children_mut(id)?.remove(name);
        for id in ids { self.entries.remove(&id); }
        self.used = used;
        Ok(())
    }

    /// Return the new locator. Previously saved locators keep their paths.
    pub fn move_entry(&mut self, source: &Handle, to: &Handle, name: &str, work: &mut Work)
        -> Result<Handle>
    {
        self.validate_name(name, work)?;
        self.owns(&source.root)?;
        self.owns(&to.root)?;
        if source.path.len() == 1 { return Err(Error::InvalidModification); }
        let entry = self.locate(source, source.kind, work)?;
        let destination = self.locate(to, Kind::Directory, work)?;
        work.check(Access::RequestReadWrite)?;
        if to.path.starts_with(&source.path) { return Err(Error::InvalidModification); }
        let mut from = source.clone();
        from.kind = Kind::Directory;
        from.path.pop();
        let parent = self.locate(&from, Kind::Directory, work)?;
        if parent == destination && name == source.name() { return Ok(source.clone()); }
        if self.children(destination)?.contains_key(name) { return Err(Error::InvalidModification); }
        let target = self.child_handle(to, name, source.kind, work)?;
        self.subtree(entry, to.path.len(), target.path_bytes()?, work)?;
        work.charge(1)?;
        self.children_mut(parent)?.remove(source.name());
        self.children_mut(destination)?.insert(name.to_owned(), entry);
        Ok(target)
    }
}
