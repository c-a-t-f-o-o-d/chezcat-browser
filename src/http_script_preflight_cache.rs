//! In-memory grants for a single native document request worker.
use super::{ScriptMethod, copy_text, copy_url};
use crate::url::HttpUrl;
use std::{
    mem::size_of,
    sync::Mutex,
    time::{Duration, Instant},
};

const MAX_GRANTS: usize = 32;
const MAX_GRANT_BYTES: usize = 16 * 1024;
const MAX_AGE_SECONDS: u64 = 600;
const DEFAULT_AGE_SECONDS: u64 = 5;

#[derive(Clone, Copy)]
pub(super) struct Key<'a> {
    pub origin: &'a str,
    pub target: &'a HttpUrl,
    pub credentialed: bool,
    pub generation: u64,
}

struct Grant {
    origin: String,
    target: HttpUrl,
    credentialed: bool,
    generation: u64,
    expires: Instant,
    methods: Vec<String>,
    headers: Vec<String>,
}

impl Grant {
    fn matches(&self, key: Key<'_>) -> bool {
        self.origin == key.origin
            && self.target == *key.target
            && self.credentialed == key.credentialed
    }
}

#[derive(Default)]
pub(crate) struct PreflightCache(Mutex<Vec<Grant>>);

impl PreflightCache {
    pub(super) fn permits(
        &self,
        key: Key<'_>,
        method: &ScriptMethod,
        headers: &[String],
        force: bool,
        now: Instant,
    ) -> bool {
        let Ok(mut grants) = self.0.lock() else {
            return false;
        };
        grants.retain(|grant| grant.expires > now);
        grants
            .iter()
            .find(|grant| grant.matches(key) && grant.generation == key.generation)
            .is_some_and(|grant| {
                let wildcard = !grant.credentialed;
                ((!force && method.cors_safelisted())
                    || method_granted(method, &grant.methods, wildcard))
                    && headers
                        .iter()
                        .all(|header| header_granted(header, &grant.headers, wildcard))
            })
    }

    pub(super) fn remember(
        &self,
        key: Key<'_>,
        methods: &[&str],
        headers: &[&str],
        age: Duration,
        now: Instant,
    ) {
        let Ok(mut grants) = self.0.lock() else {
            return;
        };
        // Replace the older response for this key as a unit so a narrower
        // grant or shorter server lifetime cannot leave stale permissions.
        grants.retain(|grant| grant.expires > now && !grant.matches(key));
        if age.is_zero() {
            return;
        }
        let footprint = size_of::<Grant>()
            + key.origin.len()
            + key.target.host.len()
            + key.target.path.len()
            + key.target.query.as_ref().map_or(0, String::len)
            + methods
                .iter()
                .chain(headers)
                .map(|token| size_of::<String>() + token.len())
                .sum::<usize>();
        if footprint > MAX_GRANT_BYTES {
            return;
        }
        let Some(expires) = now.checked_add(age) else {
            return;
        };
        let new_grant = || -> Result<Grant, String> {
            Ok(Grant {
                origin: copy_text(key.origin)?,
                target: copy_url(key.target)?,
                credentialed: key.credentialed,
                generation: key.generation,
                expires,
                methods: copy_tokens(methods)?,
                headers: copy_tokens(headers)?,
            })
        };
        let Ok(grant) = new_grant() else { return };
        if grants.len() == MAX_GRANTS {
            grants.remove(0);
        }
        if grants.try_reserve(1).is_ok() {
            grants.push(grant);
        }
    }

    pub(super) fn clear(&self) {
        if let Ok(mut grants) = self.0.lock() {
            grants.clear();
        }
    }
}

fn copy_tokens(tokens: &[&str]) -> Result<Vec<String>, String> {
    let mut copy = Vec::new();
    copy.try_reserve_exact(tokens.len())
        .map_err(|_| "Could not retain CORS cache grants.")?;
    for token in tokens {
        copy.push(copy_text(token)?);
    }
    Ok(copy)
}

pub(super) fn method_granted(
    method: &ScriptMethod,
    grants: &[impl AsRef<str>],
    wildcard: bool,
) -> bool {
    grants.iter().any(|grant| {
        let grant = grant.as_ref();
        grant == method.name() || (wildcard && grant == "*")
    })
}

pub(super) fn header_granted(name: &str, grants: &[impl AsRef<str>], wildcard: bool) -> bool {
    grants.iter().any(|grant| {
        let grant = grant.as_ref();
        grant.eq_ignore_ascii_case(name)
            || (wildcard && grant == "*" && !name.eq_ignore_ascii_case("authorization"))
    })
}

pub(super) fn max_age(headers: &[(String, String)]) -> Duration {
    let mut values = headers
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("access-control-max-age"));
    let value = values
        .next()
        .map(|(_, value)| value.trim_matches([' ', '\t']));
    let seconds = match value {
        Some(value)
            if values.next().is_none()
                && !value.is_empty()
                && value.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            value.bytes().fold(0u64, |seconds, byte| {
                (seconds * 10 + u64::from(byte - b'0')).min(MAX_AGE_SECONDS)
            })
        }
        _ => DEFAULT_AGE_SECONDS,
    };
    Duration::from_secs(seconds)
}
