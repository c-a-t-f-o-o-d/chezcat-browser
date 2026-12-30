//! Synchronous native state. Callers own prompts, feature exposure and task dispatch.
#![allow(dead_code)]
use std::collections::BTreeMap;
#[path = "permissions_model_changes.rs"]
pub mod changes;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Error {
    Descriptor,
    Limit,
    Cancelled,
    Expired,
    InvalidArgument,
    Malformed,
    Duplicate,
}
pub type Result<T> = std::result::Result<T, Error>;
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum State {
    Prompt,
    Granted,
    Denied,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Life {
    UntilRevoked,
    Until(u64),
    Session(u64),
    Once,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Moment {
    pub now: u64,
    pub session: u64,
}
impl Life {
    fn valid(self, t: Moment) -> bool {
        match self {
            Self::Until(n) => t.now < n,
            Self::Session(s) => t.session == s,
            _ => true,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Member {
    Sysex,
    UserVisibleOnly,
    PanTiltZoom,
    AllowWithoutGesture,
    AllowWithoutSanitization,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Descriptor {
    name: &'static str,
    flag: bool,
}
const NAMES: &[&str] = &[
    "geolocation",
    "notifications",
    "push",
    "midi",
    "camera",
    "microphone",
    "clipboard-read",
    "clipboard-write",
    "accelerometer",
    "gyroscope",
    "magnetometer",
    "ambient-light-sensor",
    "background-fetch",
    "background-sync",
    "periodic-background-sync",
    "persistent-storage",
    "screen-wake-lock",
    "display-capture",
    "speaker-selection",
    "idle-detection",
    "local-fonts",
    "window-management",
    "storage-access",
    "top-level-storage-access",
    "payment-handler",
    "xr-spatial-tracking",
    "nfc",
    "bluetooth",
    "device-info",
    "captured-surface-control",
    "local-network-access",
    "pointer-lock",
    "keyboard-lock",
];
impl Descriptor {
    pub fn new(name: &str, option: Option<(Member, bool)>) -> Result<Self> {
        let name = *NAMES
            .iter()
            .find(|&&n| n == name)
            .ok_or(Error::Descriptor)?;
        let expected = match name {
            "midi" => Some(Member::Sysex),
            "push" => Some(Member::UserVisibleOnly),
            "camera" => Some(Member::PanTiltZoom),
            "clipboard-write" => Some(Member::AllowWithoutGesture),
            "clipboard-read" => Some(Member::AllowWithoutSanitization),
            _ => None,
        };
        if option.is_some_and(|(k, _)| Some(k) != expected) {
            return Err(Error::Descriptor);
        }
        Ok(Self {
            name,
            flag: option.is_some_and(|(_, v)| v),
        })
    }
    pub fn name(self) -> &'static str {
        self.name
    }
    pub fn flag(self) -> bool {
        self.flag
    }
}
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Key {
    pub descriptor: Descriptor,
    pub storage: Vec<u8>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Context {
    pub secure: bool,
    pub fully_active: bool,
    /// None for features without a policy check.
    pub allowed: Option<bool>,
    pub default: State,
}
impl Context {
    fn blocked(self) -> bool {
        !self.secure || !self.fully_active || self.allowed == Some(false)
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    pub entries: usize,
    pub key_bytes: usize,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Store {
    limits: Limits,
    entries: BTreeMap<Key, (State, Life)>,
}
pub struct Control<'a> {
    pub time: Moment,
    pub stop: &'a dyn Fn() -> bool,
}
impl Control<'_> {
    fn check(&self) -> Result<()> {
        if (self.stop)() {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    }
}
impl Store {
    pub fn new(limits: Limits) -> Self {
        Self {
            limits,
            entries: BTreeMap::new(),
        }
    }
    fn check(&self, k: &Key, c: &Control<'_>) -> Result<()> {
        c.check()?;
        if k.storage.len() > self.limits.key_bytes {
            return Err(Error::Limit);
        }
        Ok(())
    }
    pub fn query(&self, k: &Key, env: Context, c: &Control<'_>) -> Result<State> {
        self.check(k, c)?;
        if env.blocked() {
            return Ok(State::Denied);
        }
        Ok(self
            .decision(k, c.time)
            .map_or(env.default, |(_, state, _)| state))
    }
    fn counterpart(k: &Key) -> Option<(Key, bool)> {
        let strong = match k.descriptor.name {
            "push" => !k.descriptor.flag,
            "midi" | "clipboard-write" | "camera" => k.descriptor.flag,
            _ => return None,
        };
        let mut other = k.clone();
        other.descriptor.flag = !other.descriptor.flag;
        Some((other, strong))
    }
    fn decision(&self, k: &Key, t: Moment) -> Option<(&Key, State, Life)> {
        let lookup = |key: &Key| {
            self.entries
                .get_key_value(key)
                .filter(|(_, (_, l))| l.valid(t))
                .map(|(key, &(s, l))| (key, s, l))
        };
        if let Some(entry) = lookup(k) {
            return Some(entry);
        }
        let (other, strong) = Self::counterpart(k)?;
        lookup(&other).filter(|(_, s, _)| {
            matches!((strong, s), (true, State::Denied) | (false, State::Granted))
        })
    }
    pub fn expire(&mut self, c: &Control<'_>) -> Result<usize> {
        c.check()?;
        let mut old = Vec::new();
        for (k, (_, l)) in &self.entries {
            c.check()?;
            if !l.valid(c.time) {
                old.push(k.clone())
            }
        }
        for k in &old {
            self.entries.remove(k);
        }
        Ok(old.len())
    }
    fn set(&mut self, k: &Key, state: State, l: Life, c: &Control<'_>) -> Result<()> {
        self.check(k, c)?;
        if !l.valid(c.time) {
            return Err(Error::Expired);
        }
        let conflict = Self::counterpart(k).and_then(|(other, strong)| {
            let &(previous, _) = self.entries.get(&other)?;
            matches!(
                (strong, state, previous),
                (true, State::Granted, State::Denied) | (false, State::Denied, State::Granted)
            )
            .then_some(other)
        });
        if conflict.is_none()
            && !self.entries.contains_key(k)
            && self.entries.len() >= self.limits.entries
        {
            self.expire(c)?;
            if self.entries.len() >= self.limits.entries {
                return Err(Error::Limit);
            }
        }
        if let Some(other) = conflict {
            self.entries.remove(&other);
        }
        self.entries.insert(k.clone(), (state, l));
        Ok(())
    }
    pub fn grant(&mut self, k: &Key, l: Life, c: &Control<'_>) -> Result<()> {
        self.set(k, State::Granted, l, c)
    }
    pub fn deny(&mut self, k: &Key, l: Life, c: &Control<'_>) -> Result<()> {
        self.set(k, State::Denied, l, c)
    }
    pub fn revoke(&mut self, k: &Key, c: &Control<'_>) -> Result<bool> {
        self.check(k, c)?;
        Ok(self.entries.remove(k).is_some())
    }
    /// A request consumes a one-use decision. Looking up status does not.
    pub fn request(
        &mut self,
        k: &Key,
        env: Context,
        c: &Control<'_>,
        prompt: impl FnOnce() -> (bool, Life),
    ) -> Result<State> {
        let mut s = self.query(k, env, c)?;
        if env.blocked() {
            return Ok(s);
        }
        if s == State::Prompt {
            let (ok, life) = prompt();
            s = if ok { State::Granted } else { State::Denied };
            if life != Life::Once {
                self.set(k, s, life, c)?
            } else {
                c.check()?
            }
        } else if let Some((source, _, Life::Once)) = self.decision(k, c.time) {
            let used = source.clone();
            self.revoke(&used, c)?;
        }
        Ok(s)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const C: Control<'static> = Control {
        time: Moment {
            now: 10,
            session: 1,
        },
        stop: &|| false,
    };
    const E: Context = Context {
        secure: true,
        fully_active: true,
        allowed: None,
        default: State::Prompt,
    };
    fn store() -> Store {
        Store::new(Limits {
            entries: 1,
            key_bytes: 2,
        })
    }
    fn key() -> Key {
        Key {
            storage: vec![1],
            descriptor: Descriptor::new("geolocation", None).unwrap(),
        }
    }
    #[test]
    fn implied_states_and_one_use() {
        for (name, member, flag) in [
            ("midi", Member::Sysex, true),
            ("push", Member::UserVisibleOnly, false),
            ("camera", Member::PanTiltZoom, true),
            ("clipboard-write", Member::AllowWithoutGesture, true),
        ] {
            let k = |v| Key {
                descriptor: Descriptor::new(name, Some((member, v))).unwrap(),
                ..key()
            };
            let (strong, weak) = (k(flag), k(!flag));
            let mut s = store();
            s.deny(&weak, Life::UntilRevoked, &C).unwrap();
            assert_eq!(s.query(&strong, E, &C), Ok(State::Denied));
            s.grant(&strong, Life::Once, &C).unwrap();
            assert_eq!(
                s.request(&weak, E, &C, || unreachable!()),
                Ok(State::Granted)
            );
            assert_eq!(s.query(&strong, E, &C), Ok(State::Prompt));
        }
    }
    #[test]
    fn typed_members() {
        for name in NAMES {
            assert!(!Descriptor::new(name, None).unwrap().flag())
        }
        assert!(Descriptor::new("midi", Some((Member::Sysex, true)))
            .unwrap()
            .flag());
        assert_eq!(
            Descriptor::new("push", Some((Member::Sysex, true))),
            Err(Error::Descriptor)
        );
        assert_eq!(Descriptor::new("MIDI", None), Err(Error::Descriptor));
    }
    #[test]
    fn blocked_context_does_not_consume_or_prompt() {
        let mut s = store();
        s.grant(&key(), Life::Once, &C).unwrap();
        for env in [
            Context { secure: false, ..E },
            Context {
                fully_active: false,
                ..E
            },
            Context {
                allowed: Some(false),
                ..E
            },
        ] {
            assert_eq!(
                s.request(&key(), env, &C, || unreachable!()),
                Ok(State::Denied)
            )
        }
        assert_eq!(s.query(&key(), E, &C), Ok(State::Granted));
        assert_eq!(
            s.request(&key(), E, &C, || unreachable!()),
            Ok(State::Granted)
        );
        assert_eq!(s.query(&key(), E, &C), Ok(State::Prompt));
    }
    #[test]
    fn expiry_and_session() {
        let mut s = store();
        for l in [Life::Session(1), Life::Until(11)] {
            s.deny(&key(), l, &C).unwrap();
            let later = Control {
                time: Moment {
                    now: 11,
                    session: 2,
                },
                ..C
            };
            assert_eq!(s.query(&key(), E, &later), Ok(State::Prompt));
            assert_eq!(s.expire(&later), Ok(1));
            assert_eq!(s.grant(&key(), l, &later), Err(Error::Expired))
        }
    }
    #[test]
    fn persist_replace_and_revoke() {
        let mut s = store();
        let k = key();
        assert_eq!(
            s.request(&k, E, &C, || (true, Life::UntilRevoked)),
            Ok(State::Granted)
        );
        s.deny(&k, Life::UntilRevoked, &C).unwrap();
        assert_eq!(s.query(&k, E, &C), Ok(State::Denied));
        assert_eq!(s.revoke(&k, &C), Ok(true));
        assert_eq!(s.revoke(&k, &C), Ok(false));
        assert_eq!(
            s.request(&k, E, &C, || (false, Life::Once)),
            Ok(State::Denied)
        );
        assert_eq!(s.query(&k, E, &C), Ok(State::Prompt))
    }
    #[test]
    fn isolation_and_limits() {
        let mut s = store();
        s.grant(&key(), Life::Once, &C).unwrap();
        let mut k = key();
        k.storage.push(2);
        assert_eq!(s.query(&k, E, &C), Ok(State::Prompt));
        assert_eq!(s.deny(&k, Life::Once, &C), Err(Error::Limit));
        k.storage.push(3);
        assert_eq!(s.query(&k, E, &C), Err(Error::Limit));
        assert_eq!(
            s.expire(&Control {
                stop: &|| true,
                ..C
            }),
            Err(Error::Cancelled)
        )
    }
}
