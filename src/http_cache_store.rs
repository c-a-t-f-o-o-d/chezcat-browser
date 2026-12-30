//! Complete-response cache. URLs and origin identities are canonical caller inputs.
#![allow(dead_code)]
use crate::http_cache::*;
use std::collections::{BTreeSet, VecDeque};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    pub origin: String,
    pub url: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    pub partition: Vec<u8>,
    pub method: String,
    pub address: Address,
}
#[derive(Clone, Debug)]
pub struct Entry {
    pub key: Key,
    pub request: Fields,
    pub status: u16,
    pub fields: Fields,
    pub body: Vec<u8>,
    pub timing: Timing,
    pub revalidate: bool,
}
#[derive(Clone, Copy)]
pub struct Limits {
    pub entry: usize,
    pub total: usize,
    pub count: usize,
}
#[derive(Clone)]
pub struct Cache {
    limits: Limits,
    used: usize,
    items: VecDeque<Entry>,
}
fn bytes(fields: &Fields, b: &mut Budget<'_>) -> Result<usize> {
    let mut n = 0usize;
    for (k, v) in fields {
        let cost = k
            .len()
            .checked_add(v.len())
            .and_then(|n| n.checked_add(4))
            .ok_or(Error::Overflow)?;
        b.spend(cost)?;
        if !token(k) || v.bytes().any(|c| c < 32 && c != 9 || c == 127) {
            return Err(Error::Syntax);
        }
        n = n.checked_add(cost).ok_or(Error::Overflow)?
    }
    Ok(n)
}
fn first<'a>(fields: &'a Fields, name: &str) -> Option<&'a str> {
    fields
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| ows(v))
}
fn cc(f: &Fields, b: &mut Budget<'_>) -> Result<Control> {
    Control::parse(&values(f, "cache-control").collect::<Vec<_>>(), b)
}
fn clean(fields: &mut Fields) {
    let mut remove: BTreeSet<String> = [
        "connection",
        "proxy-connection",
        "keep-alive",
        "te",
        "trailer",
        "transfer-encoding",
        "upgrade",
        "proxy-authenticate",
        "proxy-authentication-info",
        "proxy-authorization",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    for line in values(fields, "connection") {
        remove.extend(line.split(',').map(|s| ows(s).to_ascii_lowercase()));
    }
    fields.retain(|(k, _)| !remove.contains(&k.to_ascii_lowercase()))
}
impl Entry {
    fn weight(&self, b: &mut Budget<'_>) -> Result<usize> {
        [
            self.key.partition.len(),
            self.key.method.len(),
            self.key.address.origin.len(),
            self.key.address.url.len(),
            self.body.len(),
            bytes(&self.fields, b)?,
            bytes(&self.request, b)?,
            2,
        ]
        .into_iter()
        .try_fold(0usize, |s, n| s.checked_add(n).ok_or(Error::Overflow))
    }
    fn matches(&self, key: &Key, req: &Fields, b: &mut Budget<'_>) -> Result<bool> {
        b.spend(1)?;
        if self.key != *key {
            return Ok(false);
        }
        vary_matches(
            &values(&self.fields, "vary").collect::<Vec<_>>(),
            &self.request,
            req,
            b,
        )
    }
    pub fn conditional(&self, mut request: Fields, b: &mut Budget<'_>) -> Result<Fields> {
        bytes(&request, b)?;
        b.spend(1)?;
        if let Some(tag) = first(&self.fields, "etag") {
            if let Some((_, old)) = request
                .iter_mut()
                .find(|(k, _)| k.eq_ignore_ascii_case("if-none-match"))
            {
                if ows(old) != "*" && ows(old) != tag {
                    old.push_str(", ");
                    old.push_str(tag)
                }
            } else {
                request.push(("If-None-Match".into(), tag.into()))
            }
        }
        if let Some(date) = first(&self.fields, "last-modified") {
            if first(&request, "if-modified-since").is_none()
                && matches!(self.key.method.as_str(), "GET" | "HEAD")
            {
                request.push(("If-Modified-Since".into(), date.into()))
            }
        }
        Ok(request)
    }
    pub fn served_fields(&self, now: i64) -> Fields {
        let mut f = self.fields.clone();
        f.retain(|(k, _)| !k.eq_ignore_ascii_case("age"));
        f.push(("Age".into(), self.timing.age(now).to_string()));
        f
    }
}
pub enum Update {
    NotModified,
    Head,
}
pub struct Admission {
    pub complete: bool,
    pub understood: bool,
    pub same_content_location: bool,
}
impl Cache {
    pub fn new(limits: Limits) -> Self {
        Self {
            limits,
            used: 0,
            items: VecDeque::new(),
        }
    }
    pub fn size(&self) -> usize {
        self.used
    }
    fn candidates(&self, key: &Key, r: &Fields, b: &mut Budget<'_>) -> Result<Vec<usize>> {
        b.spend(1)?;
        bytes(r, b)?;
        let mut matches = vec![];
        for (i, e) in self.items.iter().enumerate() {
            if e.matches(key, r, b)? {
                matches.push(i)
            }
        }
        matches.sort_by_key(|&i| {
            let t = self.items[i].timing;
            (t.date.unwrap_or(t.received), t.received, i)
        });
        matches.reverse();
        Ok(matches)
    }
    /// Returns metadata for a policy decision. Only successful matches touch LRU.
    pub fn lookup(&mut self, key: &Key, r: &Fields, b: &mut Budget<'_>) -> Result<Option<&Entry>> {
        let Some(&i) = self.candidates(key, r, b)?.first() else {
            return Ok(None);
        };
        let e = self.items.remove(i).ok_or(Error::Invalid)?;
        self.items.push_back(e);
        Ok(self.items.back())
    }
    pub fn insert(&mut self, mut e: Entry, a: Admission, b: &mut Budget<'_>) -> Result<bool> {
        b.spend(1)?;
        if !a.complete || e.status == 206 || first(&e.fields, "content-range").is_some() {
            return Err(Error::Partial);
        }
        if e.weight(b)? > self.limits.entry {
            return Err(Error::Limit);
        }
        clean(&mut e.fields);
        let req = cc(&e.request, b)?;
        let res = cc(&e.fields, b)?;
        let f = Storage {
            method: &e.key.method,
            status: e.status,
            understood: a.understood,
            authorization: first(&e.request, "authorization").is_some(),
            expires: first(&e.fields, "expires").is_some(),
            same_content_location: a.same_content_location,
            complete: true,
            extension_cacheable: false,
        };
        if !may_store(f, &req, &res) {
            return Ok(false);
        }
        if e.key.method == "HEAD" && !e.body.is_empty() {
            return Err(Error::Invalid);
        }
        if e.key.method != "HEAD"
            && e.status != 204
            && values(&e.fields, "content-length").any(|s| s.parse::<usize>() != Ok(e.body.len()))
        {
            return Err(Error::Partial);
        }
        let vary: Vec<_> = values(&e.fields, "vary")
            .flat_map(|s| s.split(','))
            .map(ows)
            .collect();
        if vary
            .iter()
            .any(|&s| s == "*" || (!s.is_empty() && !token(s)))
        {
            return Ok(false);
        }
        // Remember only request fields selected by Vary.
        e.request
            .retain(|(k, _)| vary.iter().any(|v| k.eq_ignore_ascii_case(v)));
        let mut discard = BTreeSet::new();
        for (i, old) in self.items.iter().enumerate() {
            b.spend(1)?;
            if old.key == e.key
                && values(&old.fields, "vary").eq(values(&e.fields, "vary"))
                && old.matches(&e.key, &e.request, b)?
            {
                discard.insert(i);
            }
        }
        self.commit(discard, vec![e], b)?;
        Ok(true)
    }
    fn commit(
        &mut self,
        discard: BTreeSet<usize>,
        incoming: Vec<Entry>,
        b: &mut Budget<'_>,
    ) -> Result<()> {
        let mut total = 0usize;
        if incoming.len() > self.limits.count {
            return Err(Error::Limit);
        }
        for e in &incoming {
            let n = e.weight(b)?;
            if n > self.limits.entry {
                return Err(Error::Limit);
            }
            total = total.checked_add(n).ok_or(Error::Overflow)?;
        }
        if total > self.limits.total {
            return Err(Error::Limit);
        }
        let mut count = incoming.len();
        let mut keep = BTreeSet::new();
        for (i, e) in self.items.iter().enumerate().rev() {
            b.spend(1)?;
            if discard.contains(&i) {
                continue;
            }
            let n = e.weight(b)?;
            if count == self.limits.count || n > self.limits.total - total {
                break;
            }
            total += n;
            count += 1;
            keep.insert(i);
        }
        let mut i = 0;
        self.items.retain(|_| {
            let yes = keep.contains(&i);
            i += 1;
            yes
        });
        self.items.extend(incoming);
        self.used = total;
        Ok(())
    }
    /// Supply the GET key for a successful HEAD. Timing describes the revalidated
    /// response with retained date fields already accounted for.
    pub fn update(
        &mut self,
        key: &Key,
        req: &Fields,
        kind: Update,
        mut fields: Fields,
        time: Timing,
        b: &mut Budget<'_>,
    ) -> Result<usize> {
        bytes(&fields, b)?;
        clean(&mut fields);
        let tag = first(&fields, "etag");
        let modified = first(&fields, "last-modified");
        let ids = self.candidates(key, req, b)?;
        let mut remove = BTreeSet::new();
        let mut incoming = vec![];
        for &i in &ids {
            b.spend(1)?;
            let e = &self.items[i];
            let old_tag = first(&e.fields, "etag");
            let old_modified = first(&e.fields, "last-modified");
            let mut stale = false;
            match kind {
                Update::Head => {
                    if key.method != "GET" {
                        return Err(Error::Invalid);
                    }
                    stale = tag.is_some() && tag != old_tag
                        || modified.is_some() && modified != old_modified
                        || first(&fields, "content-length")
                            .is_some_and(|v| v.parse::<usize>() != Ok(e.body.len()));
                }
                Update::NotModified => {
                    let matched = if let Some(t) = tag {
                        if t.starts_with("W/") {
                            remove.is_empty()
                                && old_tag
                                    .is_some_and(|o| o.strip_prefix("W/").unwrap_or(o) == &t[2..])
                        } else {
                            old_tag == Some(t)
                        }
                    } else if modified.is_some() {
                        remove.is_empty() && modified == old_modified
                    } else {
                        ids.len() == 1 && old_tag.is_none() && old_modified.is_none()
                    };
                    if !matched {
                        continue;
                    }
                }
            }
            remove.insert(i);
            let mut refreshed = e.clone();
            refreshed.revalidate = stale;
            if !stale {
                let names: BTreeSet<_> = fields
                    .iter()
                    .map(|(k, _)| k.to_ascii_lowercase())
                    .filter(|k| k != "content-length")
                    .collect();
                refreshed
                    .fields
                    .retain(|(k, _)| !names.contains(&k.to_ascii_lowercase()));
                refreshed.fields.extend(
                    fields
                        .iter()
                        .filter(|(k, _)| names.contains(&k.to_ascii_lowercase()))
                        .cloned(),
                );
                refreshed.timing = time;
                let policy = cc(&refreshed.fields, b)?;
                if policy.has("no-store") {
                    continue;
                }
                if first(&fields, "vary").is_some() {
                    refreshed.request = req
                        .iter()
                        .filter(|(k, _)| {
                            values(&fields, "vary")
                                .flat_map(|v| v.split(','))
                                .any(|v| ows(v).eq_ignore_ascii_case(k))
                        })
                        .cloned()
                        .collect()
                }
            }
            incoming.push(refreshed)
        }
        let n = remove.len();
        if n != 0 {
            incoming.reverse();
            self.commit(remove, incoming, b)?
        }
        Ok(n)
    }
    /// Locations are resolved Location and Content-Location references.
    pub fn invalidate(
        &mut self,
        key: &Key,
        status: u16,
        locations: &[Address],
        b: &mut Budget<'_>,
    ) -> Result<usize> {
        b.spend(1)?;
        if matches!(key.method.as_str(), "GET" | "HEAD" | "OPTIONS" | "TRACE")
            || !(200..400).contains(&status)
        {
            return Ok(0);
        }
        let mut targets = BTreeSet::from([&key.address.url]);
        for a in locations {
            b.spend(1)?;
            if a.origin == key.address.origin {
                targets.insert(&a.url);
            }
        }
        let mut remove = BTreeSet::new();
        for (i, e) in self.items.iter().enumerate() {
            b.spend(1)?;
            if e.key.partition == key.partition
                && e.key.address.origin == key.address.origin
                && targets.contains(&e.key.address.url)
            {
                remove.insert(i);
            }
        }
        let n = remove.len();
        if n != 0 {
            self.commit(remove, vec![], b)?
        }
        Ok(n)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn b() -> Budget<'static> {
        Budget {
            work: 100000,
            stop: &|| false,
        }
    }
    fn key(url: &str) -> Key {
        Key {
            address: Address {
                origin: "https://a".into(),
                url: url.into(),
            },
            partition: vec![1],
            method: "GET".into(),
        }
    }
    fn fields(pairs: &[(&str, &str)]) -> Fields {
        pairs
            .iter()
            .map(|(n, v)| (n.to_string(), v.to_string()))
            .collect()
    }
    fn entry(path: &str, v: &str) -> Entry {
        Entry {
            key: key(path),
            request: fields(&[("X", v)]),
            fields: fields(&[
                ("Vary", "X"),
                ("ETag", "\"1\""),
                ("Content-Length", "1"),
                ("Connection", "Y"),
                ("Y", "gone"),
            ]),
            status: 200,
            body: vec![1],
            timing: Timing::default(),
            revalidate: false,
        }
    }
    fn admission() -> Admission {
        Admission {
            complete: true,
            understood: true,
            same_content_location: false,
        }
    }
    fn cache() -> Cache {
        Cache::new(Limits {
            entry: 512,
            total: 1024,
            count: 2,
        })
    }
    #[test]
    fn variants_partitions_and_lru() {
        let mut s = cache();
        let a = entry("a", "a");
        let bvariant = entry("a", "b");
        let k = a.key.clone();
        for e in [a.clone(), bvariant.clone()] {
            s.insert(e, admission(), &mut b()).unwrap();
        }
        let hit = s.lookup(&k, &a.request, &mut b()).unwrap().unwrap();
        assert_eq!(first(&hit.fields, "Y"), None);
        assert_eq!(
            first(&hit.conditional(vec![], &mut b()).unwrap(), "if-none-match"),
            Some("\"1\"")
        );
        s.insert(entry("b", "c"), admission(), &mut b()).unwrap();
        assert!(s.lookup(&k, &bvariant.request, &mut b()).unwrap().is_none());
        assert!(s
            .lookup(
                &Key {
                    partition: vec![0],
                    ..k
                },
                &a.request,
                &mut b()
            )
            .unwrap()
            .is_none());
    }
    #[test]
    fn not_modified_and_head() {
        let mut s = cache();
        let e = entry("a", "a");
        s.insert(e.clone(), admission(), &mut b()).unwrap();
        let mut update = |tag| {
            s.update(
                &e.key,
                &e.request,
                Update::NotModified,
                fields(&[("ETag", tag), ("Content-Length", "6"), ("New", "yes")]),
                Timing::default(),
                &mut b(),
            )
        };
        assert_eq!(update("\"bad\""), Ok(0));
        assert_eq!(update("W/\"1\""), Ok(1));
        let hit = s.lookup(&e.key, &e.request, &mut b()).unwrap().unwrap();
        assert_eq!(first(&hit.fields, "content-length"), Some("1"));
        assert_eq!(first(&hit.fields, "new"), Some("yes"));
        s.update(
            &e.key,
            &e.request,
            Update::Head,
            fields(&[("Content-Length", "2")]),
            Timing::default(),
            &mut b(),
        )
        .unwrap();
        assert!(
            s.lookup(&e.key, &e.request, &mut b())
                .unwrap()
                .unwrap()
                .revalidate
        );
    }
    #[test]
    fn unsafe_method_resolved_locations() {
        let mut s = cache();
        for name in ["a", "b"] {
            s.insert(entry(name, ""), admission(), &mut b()).unwrap();
        }
        let k = Key {
            method: "DELETE".into(),
            ..key("a")
        };
        assert_eq!(s.invalidate(&k, 500, &[], &mut b()), Ok(0));
        assert_eq!(
            s.invalidate(
                &k,
                302,
                &[Address {
                    origin: "https://b".into(),
                    url: "b".into()
                }],
                &mut b()
            ),
            Ok(1)
        );
        assert_eq!(s.invalidate(&k, 200, &[key("b").address], &mut b()), Ok(1));
        assert_eq!(s.size(), 0)
    }
    #[test]
    fn partial_and_oversize_are_atomic() {
        let mut s = cache();
        let mut e = entry("a", "x");
        e.status = 206;
        assert_eq!(
            s.insert(e.clone(), admission(), &mut b()),
            Err(Error::Partial)
        );
        e.status = 200;
        e.body.resize(600, 0);
        assert_eq!(s.insert(e, admission(), &mut b()), Err(Error::Limit));
        assert_eq!(
            s.insert(entry("x", ""), admission(), &mut Budget { work: 0, ..b() }),
            Err(Error::Limit)
        );
        assert_eq!(s.size(), 0)
    }
}
