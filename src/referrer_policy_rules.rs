//! Referrer policy over canonical URL components. No username, password or
//! fragment is ever copied into an outgoing referrer.
#![allow(dead_code)]
use crate::secure_context::{Address, Budget, Error, Host, Origin, Policy as Trust, Tuple};
type Result<T> = std::result::Result<T, Error>;
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Policy {
    None,
    WhenSafe,
    SameOrigin,
    Origin,
    StrictOrigin,
    OriginWhenCross,
    #[default]
    StrictOriginWhenCross,
    Unsafe,
}
impl Policy {
    pub fn attribute(s: &str) -> Option<Self> {
        [
            ("no-referrer", Self::None),
            ("no-referrer-when-downgrade", Self::WhenSafe),
            ("same-origin", Self::SameOrigin),
            ("origin", Self::Origin),
            ("strict-origin", Self::StrictOrigin),
            ("origin-when-cross-origin", Self::OriginWhenCross),
            (
                "strict-origin-when-cross-origin",
                Self::StrictOriginWhenCross,
            ),
            ("unsafe-url", Self::Unsafe),
        ]
        .into_iter()
        .find(|(n, _)| s.eq_ignore_ascii_case(n))
        .map(|(_, v)| v)
    }
    pub fn header(lines: &[&str], b: &mut Budget<'_>) -> Result<Option<Self>> {
        let mut last = None;
        b.step()?;
        for s in lines {
            let (mut start, mut quoted, mut escape) = (0, false, false);
            for (i, ch) in s.char_indices() {
                b.step()?;
                if escape {
                    escape = false;
                    continue;
                }
                if quoted && ch == '\\' {
                    escape = true
                } else if ch == '"' {
                    quoted = !quoted
                } else if ch == ',' && !quoted {
                    last = Self::attribute(s[start..i].trim_matches([' ', '\t'])).or(last);
                    start = i + 1
                }
            }
            last = Self::attribute(s[start..].trim_matches([' ', '\t'])).or(last)
        }
        Ok(last)
    }
}
#[derive(Clone, Copy)]
pub struct Url<'a> {
    pub authority: Tuple<'a>,
    pub path: &'a str,
    pub query: Option<&'a str>,
    pub username: &'a str,
    pub password: &'a str,
    pub fragment: Option<&'a str>,
}
pub enum Source<'a> {
    None,
    Explicit(Url<'a>),
    Worker(Url<'a>),
    /// Current document first. None represents a srcdoc ancestor step.
    Window {
        opaque: bool,
        chain: &'a [Option<Url<'a>>],
    },
}
pub struct Target<'a> {
    pub origin: Origin<'a>,
    pub address: Address<'a>,
    pub unsecured_http: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Detail {
    Omit,
    Root,
    Full,
}
pub struct Options {
    pub policy: Policy,
    pub previous: Detail,
    pub privacy_floor: bool,
    pub max_bytes: usize,
}
pub fn determine(
    source: Source<'_>,
    to: Target<'_>,
    options: Options,
    trust: &Trust<'_>,
    b: &mut Budget<'_>,
) -> Result<(Detail, Option<String>)> {
    use Detail::*;
    let omit = Ok((Omit, None));
    b.step()?;
    if options.policy == Policy::None || options.previous == Omit {
        return omit;
    }
    let url = match source {
        Source::None | Source::Window { opaque: true, .. } => return omit,
        Source::Explicit(u) | Source::Worker(u) => u,
        Source::Window { chain, .. } => {
            let mut resolved = None;
            for u in chain {
                b.step()?;
                if u.is_some() {
                    resolved = *u;
                    break;
                }
            }
            let Some(u) = resolved else { return omit };
            u
        }
    };
    let t = url.authority;
    if matches!(t.scheme, "data" | "about" | "blob") {
        return omit;
    }
    if options.privacy_floor && matches!(t.scheme, "https" | "wss") && to.unsecured_http {
        return omit;
    }
    let origin = Origin::Tuple(t);
    let same = origin == to.origin;
    let downgrade = trust.address(Address::Other(origin), b)? && !trust.address(to.address, b)?;
    let mut detail = match options.policy {
        Policy::None => Omit,
        Policy::Unsafe => Full,
        Policy::Origin => Root,
        Policy::SameOrigin => {
            if same {
                Full
            } else {
                Omit
            }
        }
        Policy::WhenSafe => {
            if downgrade {
                Omit
            } else {
                Full
            }
        }
        Policy::StrictOrigin => {
            if downgrade {
                Omit
            } else {
                Root
            }
        }
        Policy::OriginWhenCross => {
            if same {
                Full
            } else {
                Root
            }
        }
        Policy::StrictOriginWhenCross => {
            if same {
                Full
            } else if downgrade {
                Omit
            } else {
                Root
            }
        }
    }
    .min(options.previous);
    if detail == Omit {
        return omit;
    }
    let cap = options.max_bytes;
    let host = match t.host {
        Host::Name(n) => {
            if n.len() > cap {
                return Err(Error::Limit);
            }
            if n.contains(['@', '/', '#', '?', '\\', ':']) {
                return omit;
            }
            n.to_owned()
        }
        Host::V4(v) => std::net::Ipv4Addr::from(v).to_string(),
        Host::V6(v) => format!("[{}]", std::net::Ipv6Addr::from(v)),
    };
    if t.scheme.len() > cap
        || t.scheme.is_empty()
        || !t
            .scheme
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"+-.".contains(&c))
    {
        return Err(Error::Limit);
    }
    let mut serialized = format!("{}://{}", t.scheme, host);
    if let Some(port) = t.port {
        serialized.push(':');
        serialized.push_str(&port.to_string())
    }
    let path = if url.path.is_empty() { "/" } else { url.path };
    let length = serialized
        .len()
        .saturating_add(path.len())
        .saturating_add(url.query.map_or(0, |v| 1usize.saturating_add(v.len())));
    if length > 4096 {
        detail = Root
    }
    if detail == Root {
        serialized.push('/')
    } else {
        if length > cap {
            return Err(Error::Limit);
        }
        if !path.starts_with('/')
            || path.contains(['?', '#'])
            || url.query.is_some_and(|q| q.contains('#'))
        {
            return omit;
        }
        serialized.push_str(path);
        if let Some(q) = url.query {
            serialized.push('?');
            serialized.push_str(q)
        }
    }
    if serialized.len() > cap {
        return Err(Error::Limit);
    }
    if !serialized.is_ascii() || serialized.bytes().any(|c| c <= 32 || c == 127) {
        return omit;
    }
    Ok((detail, Some(serialized)))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn b() -> Budget<'static> {
        Budget {
            remaining: 10000,
            cancelled: &|| false,
        }
    }
    const TRUST: Trust<'static> = Trust {
        trust_file: true,
        localhost_only_resolves_to_loopback: true,
        authenticated_schemes: &[],
        trusted_origins: &[],
    };
    fn u() -> Url<'static> {
        Url {
            authority: Tuple {
                scheme: "https",
                host: Host::Name("example.org"),
                port: None,
            },
            path: "/a",
            query: Some("q"),
            username: "user",
            password: "secret",
            fragment: Some("frag"),
        }
    }
    fn target(t: Tuple<'_>) -> Target<'_> {
        Target {
            origin: Origin::Tuple(t),
            address: Address::Other(Origin::Tuple(t)),
            unsecured_http: t.scheme == "http",
        }
    }
    fn options(policy: Policy) -> Options {
        Options {
            policy,
            previous: Detail::Full,
            privacy_floor: false,
            max_bytes: 4096,
        }
    }
    #[test]
    fn keyword_sources() {
        assert_eq!(Policy::attribute("ORigin"), Some(Policy::Origin));
        assert_eq!(Policy::attribute("origin, unsafe-url"), None);
        assert_eq!(
            Policy::header(
                &[
                    "origin, future",
                    "same-origin, \"x, unsafe-url, y\", unknown"
                ],
                &mut b()
            ),
            Ok(Some(Policy::SameOrigin))
        );
        assert_eq!(
            Policy::header(
                &["x"],
                &mut Budget {
                    remaining: 0,
                    ..b()
                }
            ),
            Err(Error::Limit)
        );
        assert_eq!(Policy::default(), Policy::StrictOriginWhenCross)
    }
    #[test]
    fn policy_matrix() {
        use Detail::*;
        use Policy::*;
        let t = u().authority;
        for (policy, expected) in [
            (Policy::None, [Omit, Omit, Omit]),
            (WhenSafe, [Full, Full, Omit]),
            (SameOrigin, [Full, Omit, Omit]),
            (Origin, [Root, Root, Root]),
            (StrictOrigin, [Root, Root, Omit]),
            (OriginWhenCross, [Full, Root, Root]),
            (StrictOriginWhenCross, [Full, Root, Omit]),
            (Unsafe, [Full, Full, Full]),
        ] {
            for (to, want) in [
                t,
                Tuple {
                    port: Some(444),
                    ..t
                },
                Tuple {
                    scheme: "http",
                    ..t
                },
            ]
            .into_iter()
            .zip(expected)
            {
                let (d, s) = determine(
                    Source::Explicit(u()),
                    target(to),
                    options(policy),
                    &TRUST,
                    &mut b(),
                )
                .unwrap();
                assert_eq!(d, want);
                assert_eq!(
                    s.as_deref(),
                    match d {
                        Omit => Option::None,
                        Root => Some("https://example.org/"),
                        Full => Some("https://example.org/a?q"),
                    }
                )
            }
        }
    }
    #[test]
    fn local_sources_inheritance_and_floor() {
        let mut url = u();
        let local = Tuple {
            scheme: "http",
            host: Host::V4([127, 0, 0, 1]),
            port: None,
        };
        let opt = options(Policy::default());
        for floor in [true, false] {
            let got = determine(
                Source::Window {
                    opaque: false,
                    chain: &[None, Some(url)],
                },
                target(local),
                Options {
                    privacy_floor: floor,
                    ..opt
                },
                &TRUST,
                &mut b(),
            )
            .unwrap();
            assert_eq!(got.0, if floor { Detail::Omit } else { Detail::Root })
        }
        for scheme in ["data", "blob", "about"] {
            url.authority.scheme = scheme;
            assert_eq!(
                determine(
                    Source::Worker(url),
                    target(local),
                    opt_copy(),
                    &TRUST,
                    &mut b()
                )
                .unwrap()
                .0,
                Detail::Omit
            )
        }
        fn opt_copy() -> Options {
            options(Policy::Unsafe)
        }
    }
    #[test]
    fn serialized_boundary() {
        let t = u().authority;
        for (size, detail) in [(4096, Detail::Full), (4097, Detail::Root)] {
            let path = format!("/{}", "x".repeat(size - "https://example.org/".len()));
            let url = Url {
                path: &path,
                query: None,
                ..u()
            };
            assert_eq!(
                determine(
                    Source::Explicit(url),
                    target(t),
                    options(Policy::Unsafe),
                    &TRUST,
                    &mut b()
                )
                .unwrap()
                .0,
                detail
            )
        }
        assert_eq!(
            determine(
                Source::None,
                target(t),
                options(Policy::Unsafe),
                &TRUST,
                &mut Budget {
                    cancelled: &|| true,
                    ..b()
                }
            ),
            Err(Error::Cancelled)
        )
    }
}
