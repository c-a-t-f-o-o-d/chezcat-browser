//! Trust decisions on native URL records. Host names and ports are URL-canonical.
#![allow(dead_code)]

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Host<'a> {
    Name(&'a str),
    V4([u8; 4]),
    V6([u8; 16]),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Tuple<'a> {
    pub scheme: &'a str,
    pub host: Host<'a>,
    pub port: Option<u16>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Origin<'a> {
    Opaque,
    Tuple(Tuple<'a>),
}

#[derive(Clone, Copy, Debug)]
pub enum Address<'a> {
    AboutBlank,
    AboutSrcdoc,
    Data,
    Blob { creator: Origin<'a> },
    Other(Origin<'a>),
}

pub struct Policy<'a> {
    pub localhost_only_resolves_to_loopback: bool,
    pub trust_file: bool,
    pub authenticated_schemes: &'a [&'a str],
    pub trusted_origins: &'a [Tuple<'a>],
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Limit,
    Cancelled,
}

/// Charge each visited record, including each configuration lookup.
pub struct Budget<'a> {
    pub remaining: usize,
    pub cancelled: &'a dyn Fn() -> bool,
}
impl Budget<'_> {
    pub fn step(&mut self) -> Result<(), Error> {
        if (self.cancelled)() {
            return Err(Error::Cancelled);
        }
        self.remaining = self.remaining.checked_sub(1).ok_or(Error::Limit)?;
        Ok(())
    }
}
fn loopback(host: Host<'_>, local_dns: bool) -> bool {
    match host {
        Host::V4([first, ..]) => first == 127,
        Host::V6(bytes) => bytes == std::net::Ipv6Addr::LOCALHOST.octets(),
        Host::Name(n) => {
            let name = n.strip_suffix('.').unwrap_or(n);
            local_dns
                && (name.eq_ignore_ascii_case("localhost")
                    || name
                        .get(name.len().saturating_sub(10)..)
                        .is_some_and(|s| s.eq_ignore_ascii_case(".localhost")))
        }
    }
}
impl Policy<'_> {
    pub fn origin(&self, origin: Origin<'_>, b: &mut Budget<'_>) -> Result<bool, Error> {
        b.step()?;
        let Origin::Tuple(t) = origin else {
            return Ok(false);
        };
        if matches!(t.scheme, "https" | "wss")
            || loopback(t.host, self.localhost_only_resolves_to_loopback)
            || (t.scheme == "file" && self.trust_file)
        {
            return Ok(true);
        }
        for &scheme in self.authenticated_schemes {
            b.step()?;
            if t.scheme == scheme {
                return Ok(true);
            }
        }
        for &allowed in self.trusted_origins {
            b.step()?;
            if t == allowed {
                return Ok(true);
            }
        }
        Ok(false)
    }
    pub fn address(&self, url: Address<'_>, b: &mut Budget<'_>) -> Result<bool, Error> {
        b.step()?;
        match url {
            Address::AboutBlank | Address::AboutSrcdoc | Address::Data => Ok(true),
            Address::Blob { creator: o } | Address::Other(o) => self.origin(o, b),
        }
    }
    /// HTML environment predicate. Pass the creation record, never the current location.
    pub fn environment(&self, env: Environment<'_>, b: &mut Budget<'_>) -> Result<bool, Error> {
        b.step()?;
        match env {
            Environment::Worker { first_owner_secure } => Ok(first_owner_secure == Some(true)),
            Environment::Worklet => Ok(true),
            Environment::TopLevelCreation(Address::Data) => Ok(false),
            Environment::TopLevelCreation(url) => self.address(url, b),
        }
    }
    /// Framed-document check. Ancestors are creation records from outermost to parent.
    /// An opener is not an ancestor, even when it was insecure.
    pub fn document(
        &self,
        creation: Address<'_>,
        ancestors: &[Address<'_>],
        _opener_secure: Option<bool>,
        b: &mut Budget<'_>,
    ) -> Result<bool, Error> {
        let top = ancestors.first().copied().unwrap_or(creation);
        if !self.environment(Environment::TopLevelCreation(top), b)? {
            return Ok(false);
        }
        for &ancestor in ancestors.iter().skip(1) {
            if !self.address(ancestor, b)? {
                return Ok(false);
            }
        }
        if ancestors.is_empty() {
            Ok(true)
        } else {
            self.address(creation, b)
        }
    }
}
pub enum Environment<'a> {
    Worker { first_owner_secure: Option<bool> },
    Worklet,
    TopLevelCreation(Address<'a>),
}

#[cfg(test)]
mod tests {
    use super::*;
    const P: Policy<'static> = Policy {
        localhost_only_resolves_to_loopback: true,
        trust_file: true,
        authenticated_schemes: &[],
        trusted_origins: &[],
    };
    fn budget() -> Budget<'static> {
        Budget {
            remaining: 100,
            cancelled: &|| false,
        }
    }
    fn tuple<'a>(scheme: &'a str, host: Host<'a>) -> Tuple<'a> {
        Tuple {
            scheme,
            host,
            port: None,
        }
    }
    fn site(s: &str) -> Origin<'_> {
        Origin::Tuple(tuple(s, Host::Name("example.com")))
    }
    #[test]
    fn origin_branches_and_exact_exception() {
        let mut b = budget();
        assert_eq!(P.origin(Origin::Opaque, &mut b), Ok(false));
        for scheme in ["https", "wss", "file"] {
            assert_eq!(P.origin(site(scheme), &mut b), Ok(true))
        }
        let mut t = tuple("http", Host::Name("example.com"));
        t.port = Some(4000);
        let p = Policy {
            trust_file: false,
            trusted_origins: &[t],
            authenticated_schemes: &["package"],
            ..P
        };
        for scheme in ["file", "ws", "http", "httpsx"] {
            assert_eq!(p.origin(site(scheme), &mut b), Ok(false))
        }
        assert_eq!(p.origin(site("package"), &mut b), Ok(true));
        assert_eq!(p.origin(Origin::Tuple(t), &mut b), Ok(true));
    }
    #[test]
    fn loopback_boundaries() {
        for n in [126, 127, 128] {
            for tail in [0, 255] {
                assert_eq!(loopback(Host::V4([n, tail, tail, tail]), false), n == 127)
            }
        }
        for n in [0, 1, 2] {
            assert_eq!(loopback(Host::V6(u128::to_be_bytes(n)), true), n == 1)
        }
        assert!(!loopback(
            Host::V6(std::net::Ipv4Addr::LOCALHOST.to_ipv6_mapped().octets()),
            true
        ));
        for n in ["localhost", "localhost.", "a.localhost", "a.b.LOCALHOST."] {
            assert!(loopback(Host::Name(n), true));
            assert!(!loopback(Host::Name(n), false))
        }
        for n in [
            "localhost..",
            "badlocalhost",
            "localhost.invalid",
            "127.0.0.1",
            "::1",
            "☃☃☃☃",
        ] {
            assert!(!loopback(Host::Name(n), true))
        }
    }
    #[test]
    fn special_urls_and_provenance() {
        for u in [Address::AboutBlank, Address::AboutSrcdoc, Address::Data] {
            assert_eq!(P.address(u, &mut budget()), Ok(true))
        }
        for (creator, yes) in [
            (site("https"), true),
            (site("http"), false),
            (Origin::Opaque, false),
        ] {
            assert_eq!(P.address(Address::Blob { creator }, &mut budget()), Ok(yes))
        }
        assert_eq!(
            P.document(Address::Data, &[], Some(true), &mut budget()),
            Ok(false)
        );
    }
    #[test]
    fn framed_documents_and_openers() {
        let s = Address::Other(site("https"));
        let i = Address::Other(site("http"));
        for (child, chain, expected) in [
            (s, &[][..], true),
            (s, &[s][..], true),
            (i, &[s], false),
            (s, &[i], false),
            (s, &[s, i, s], false),
            (s, &[Address::Data], false),
        ] {
            for opener in [None, Some(false), Some(true)] {
                assert_eq!(
                    P.document(child, chain, opener, &mut budget()),
                    Ok(expected)
                )
            }
        }
    }
    #[test]
    fn settings_owner_and_worklet() {
        for owner in [None, Some(false), Some(true)] {
            assert_eq!(
                P.environment(
                    Environment::Worker {
                        first_owner_secure: owner
                    },
                    &mut budget()
                ),
                Ok(owner == Some(true))
            )
        }
        assert_eq!(P.environment(Environment::Worklet, &mut budget()), Ok(true));
    }
    #[test]
    fn bounds_and_cancellation() {
        let mut b = Budget {
            remaining: 0,
            ..budget()
        };
        assert_eq!(P.address(Address::Data, &mut b), Err(Error::Limit));

        let stop = std::cell::Cell::new(false);
        let cancel = || stop.replace(true);
        let mut b = Budget {
            remaining: 10,
            cancelled: &cancel,
        };
        assert_eq!(
            P.document(Address::Data, &[Address::AboutBlank], None, &mut b),
            Err(Error::Cancelled)
        );
    }
}
