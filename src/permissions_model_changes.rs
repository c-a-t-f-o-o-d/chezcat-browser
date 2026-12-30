//! Status updates are delivered on a caller-driven task turn.
use super::*;

#[derive(Clone)]
struct Watch {
    id: u64,
    key: Key,
    context: Context,
    last: State,
}
#[derive(Default)]
pub struct Observers {
    watches: Vec<Watch>,
}
#[derive(Debug, PartialEq, Eq)]
pub struct Change {
    pub id: u64,
    pub before: State,
    pub after: State,
}
impl Observers {
    pub fn watch(
        &mut self,
        id: u64,
        key: Key,
        context: Context,
        store: &Store,
        c: &Control<'_>,
        max: usize,
    ) -> Result<()> {
        let last = store.query(&key, context, c)?;
        if self.watches.len() >= max {
            return Err(Error::Limit);
        }
        for w in &self.watches {
            c.check()?;
            if w.id == id {
                return Err(Error::Duplicate);
            }
        }
        self.watches.push(Watch {
            id,
            key,
            context,
            last,
        });
        Ok(())
    }
    pub fn remove(&mut self, id: u64, c: &Control<'_>) -> Result<bool> {
        c.check()?;
        for (i, w) in self.watches.iter().enumerate() {
            c.check()?;
            if w.id == id {
                self.watches.remove(i);
                return Ok(true);
            }
        }
        Ok(false)
    }
    pub fn update_context(&mut self, id: u64, context: Context, c: &Control<'_>) -> Result<bool> {
        c.check()?;
        for w in &mut self.watches {
            c.check()?;
            if w.id == id {
                w.context = context;
                return Ok(true);
            }
        }
        Ok(false)
    }
    /// Compare at dispatch so intermediate transitions, including a change back,
    /// coalesce. A failed turn never advances a partially delivered set.
    pub fn dispatch(&mut self, store: &Store, c: &Control<'_>, max: usize) -> Result<Vec<Change>> {
        c.check()?;
        let mut out = vec![];
        let mut indices = vec![];
        for (i, w) in self.watches.iter().enumerate() {
            c.check()?;
            if !w.context.fully_active {
                continue;
            }
            let after = store.query(&w.key, w.context, c)?;
            if after != w.last {
                if out.len() >= max {
                    return Err(Error::Limit);
                }
                indices.push(i);
                out.push(Change {
                    id: w.id,
                    before: w.last,
                    after,
                });
            }
        }
        for (i, change) in indices.into_iter().zip(&out) {
            self.watches[i].last = change.after
        }
        Ok(out)
    }
}

pub struct Parameters<'a> {
    pub name: Option<&'a str>,
    pub option: Option<(Member, bool)>,
    pub state: Option<&'a str>,
    /// Resolved top-level and embedded origin key, in the selected user context.
    pub target: Option<&'a [u8]>,
}
pub fn set_permission(
    store: &mut Store,
    p: Parameters<'_>,
    current: &[u8],
    appropriate: impl FnOnce(Descriptor, State) -> bool,
    c: &Control<'_>,
) -> Result<()> {
    c.check()?;
    let descriptor = Descriptor::new(p.name.ok_or(Error::InvalidArgument)?, p.option)
        .map_err(|_| Error::InvalidArgument)?;
    let s = match p.state {
        Some("granted") => State::Granted,
        Some("denied") => State::Denied,
        Some("prompt") => State::Prompt,
        _ => return Err(Error::InvalidArgument),
    };
    if !appropriate(descriptor, s) {
        return Err(Error::InvalidArgument);
    }
    let target = p.target.unwrap_or(current);
    if target.len() > store.limits.key_bytes {
        return Err(Error::Limit);
    }
    let key = Key {
        descriptor,
        storage: target.to_vec(),
    };
    store.set(&key, s, Life::UntilRevoked, c)
}

fn take<'a>(input: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
    let (head, tail) = input.split_at_checked(n).ok_or(Error::Malformed)?;
    *input = tail;
    Ok(head)
}
fn number<const N: usize>(input: &mut &[u8]) -> Result<[u8; N]> {
    take(input, N)?.try_into().map_err(|_| Error::Malformed)
}
fn add(out: &mut Vec<u8>, v: &[u8], max: usize) -> Result<()> {
    if v.len() > max.saturating_sub(out.len()) {
        return Err(Error::Limit);
    }
    out.try_reserve(v.len()).map_err(|_| Error::Limit)?;
    out.extend_from_slice(v);
    Ok(())
}
impl Store {
    /// PM1 indexes the fixed descriptor table. Change version if indices change.
    pub fn encode(&self, max: usize, c: &Control<'_>) -> Result<Vec<u8>> {
        c.check()?;
        let mut out = vec![];
        add(&mut out, b"PM1", max)?;
        add(
            &mut out,
            &u32::try_from(self.entries.len())
                .map_err(|_| Error::Limit)?
                .to_le_bytes(),
            max,
        )?;
        for (k, &(s, life)) in &self.entries {
            c.check()?;
            let index = NAMES
                .iter()
                .position(|&n| n == k.descriptor.name)
                .and_then(|i| u8::try_from(i).ok())
                .ok_or(Error::Descriptor)?;
            let (kind, arg) = match life {
                Life::UntilRevoked => (0, None),
                Life::Once => (1, None),
                Life::Session(n) => (2, Some(n)),
                Life::Until(n) => (3, Some(n)),
            };
            let state = match s {
                State::Prompt => 0,
                State::Granted => 1,
                State::Denied => 2,
            };
            add(
                &mut out,
                &[index, (k.descriptor.flag as u8) << 4 | state << 2 | kind],
                max,
            )?;
            if let Some(n) = arg {
                add(&mut out, &n.to_le_bytes(), max)?
            }
            add(
                &mut out,
                &u32::try_from(k.storage.len())
                    .map_err(|_| Error::Limit)?
                    .to_le_bytes(),
                max,
            )?;
            add(&mut out, &k.storage, max)?;
        }
        Ok(out)
    }
    pub fn decode(mut input: &[u8], limits: Limits, max: usize, c: &Control<'_>) -> Result<Self> {
        c.check()?;
        if input.len() > max {
            return Err(Error::Limit);
        }
        if take(&mut input, 3)? != b"PM1" {
            return Err(Error::Malformed);
        }
        let count = u32::from_le_bytes(number(&mut input)?) as usize;
        if count > limits.entries {
            return Err(Error::Limit);
        }
        let mut store = Store::new(limits);
        for _ in 0..count {
            c.check()?;
            let [index, bits] = number(&mut input)?;
            let name = *NAMES.get(index as usize).ok_or(Error::Malformed)?;
            if bits > 31 {
                return Err(Error::Malformed);
            }
            let flag = bits & 16 != 0;
            if flag
                && !matches!(
                    name,
                    "camera" | "midi" | "clipboard-write" | "clipboard-read" | "push"
                )
            {
                return Err(Error::Malformed);
            }
            let state = match bits >> 2 & 3 {
                0 => State::Prompt,
                1 => State::Granted,
                2 => State::Denied,
                _ => return Err(Error::Malformed),
            };
            let life = match bits & 3 {
                0 => Life::UntilRevoked,
                1 => Life::Once,
                2 => Life::Session(u64::from_le_bytes(number(&mut input)?)),
                _ => Life::Until(u64::from_le_bytes(number(&mut input)?)),
            };
            let size = u32::from_le_bytes(number(&mut input)?) as usize;
            if size > limits.key_bytes {
                return Err(Error::Limit);
            }
            let k = Key {
                descriptor: Descriptor { name, flag },
                storage: take(&mut input, size)?.to_vec(),
            };
            if store
                .entries
                .last_key_value()
                .is_some_and(|(last, _)| last >= &k)
            {
                return Err(Error::Malformed);
            }
            if let Some((other, strong)) = Self::counterpart(&k) {
                if let Some(&(previous, _)) = store.entries.get(&other) {
                    if matches!(
                        (strong, state, previous),
                        (true, State::Granted, State::Denied)
                            | (false, State::Denied, State::Granted)
                    ) {
                        return Err(Error::Malformed);
                    }
                }
            }
            store.entries.insert(k, (state, life));
        }
        if !input.is_empty() {
            return Err(Error::Malformed);
        }
        Ok(store)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const C: Control<'static> = Control {
        time: Moment { now: 1, session: 2 },
        stop: &|| false,
    };
    const E: Context = Context {
        secure: true,
        fully_active: true,
        allowed: Some(true),
        default: State::Prompt,
    };
    const L: Limits = Limits {
        entries: 8,
        key_bytes: 4,
    };
    fn key(n: u8) -> Key {
        Key {
            storage: vec![n],
            descriptor: Descriptor::new("midi", Some((Member::Sysex, true))).unwrap(),
        }
    }
    fn params() -> Parameters<'static> {
        Parameters {
            name: Some("midi"),
            option: Some((Member::Sysex, true)),
            state: Some("granted"),
            target: None,
        }
    }
    #[test]
    fn webdriver_midi_and_errors() {
        let mut s = Store::new(L);
        set_permission(&mut s, params(), &[1], |_, _| true, &C).unwrap();
        assert_eq!(s.query(&key(1), E, &C), Ok(State::Granted));
        for p in [
            Parameters {
                state: None,
                ..params()
            },
            Parameters {
                state: Some("grant"),
                ..params()
            },
            Parameters {
                name: Some("camera"),
                ..params()
            },
            Parameters {
                name: None,
                ..params()
            },
        ] {
            assert_eq!(
                set_permission(&mut s, p, &[], |_, _| true, &C),
                Err(Error::InvalidArgument)
            )
        }
        assert_eq!(
            set_permission(&mut s, params(), &[], |_, _| false, &C),
            Err(Error::InvalidArgument)
        );
        set_permission(
            &mut s,
            Parameters {
                target: Some(&[2]),
                state: Some("prompt"),
                ..params()
            },
            &[1],
            |_, _| true,
            &C,
        )
        .unwrap();
        assert_eq!(
            s.query(
                &key(2),
                Context {
                    default: State::Denied,
                    ..E
                },
                &C
            ),
            Ok(State::Prompt)
        );
    }
    #[test]
    fn registration_order_coalescing_and_atomic_dispatch() {
        let mut o = Observers::default();
        let mut s = Store::new(L);
        for id in [9, 2, 3] {
            o.watch(id, key(if id == 3 { 2 } else { 1 }), E, &s, &C, 4)
                .unwrap()
        }
        assert_eq!(o.watch(9, key(1), E, &s, &C, 4), Err(Error::Duplicate));
        s.deny(&key(1), Life::Once, &C).unwrap();
        s.revoke(&key(1), &C).unwrap();
        assert!(o.dispatch(&s, &C, 0).unwrap().is_empty());
        s.grant(&key(1), Life::Until(2), &C).unwrap();
        assert_eq!(o.dispatch(&s, &C, 1), Err(Error::Limit));
        assert_eq!(
            o.dispatch(&s, &C, 2)
                .unwrap()
                .iter()
                .map(|v| v.id)
                .collect::<Vec<_>>(),
            [9, 2]
        );
        o.update_context(
            2,
            Context {
                fully_active: false,
                ..E
            },
            &C,
        )
        .unwrap();
        let later = Control {
            time: Moment { now: 2, session: 2 },
            ..C
        };
        assert_eq!(
            o.dispatch(&s, &later, 1).unwrap(),
            [Change {
                id: 9,
                before: State::Granted,
                after: State::Prompt
            }]
        );
        assert!(o.remove(9, &C).unwrap())
    }
    #[test]
    fn binary_roundtrip_and_truncation() {
        let mut s = Store::new(L);
        for (n, l) in [
            Life::UntilRevoked,
            Life::Session(2),
            Life::Once,
            Life::Until(u64::MAX),
        ]
        .into_iter()
        .enumerate()
        {
            s.grant(&key(n as u8), l, &C).unwrap()
        }
        let mut data = s.encode(200, &C).unwrap();
        let n = data.len();
        assert_eq!(Store::decode(&data, L, n, &C), Ok(s.clone()));
        for i in 0..n {
            assert_eq!(Store::decode(&data[..i], L, n, &C), Err(Error::Malformed))
        }
        assert_eq!(s.encode(n - 1, &C), Err(Error::Limit));
        assert_eq!(Store::decode(&data, L, n - 1, &C), Err(Error::Limit));
        assert_eq!(
            s.encode(
                n,
                &Control {
                    stop: &|| true,
                    ..C
                }
            ),
            Err(Error::Cancelled)
        );
        for (i, b) in [(0, 0), (7, 255), (8, 255), (8, 12), (7, 0)] {
            let mut bad = data.clone();
            bad[i] = b;
            assert_eq!(Store::decode(&bad, L, n, &C), Err(Error::Malformed))
        }
        data.push(0);
        assert_eq!(Store::decode(&data, L, n + 1, &C), Err(Error::Malformed));
    }
}
