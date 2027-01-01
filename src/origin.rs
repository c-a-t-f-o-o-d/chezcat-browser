//! The origin of a document: who it is when a page asks to touch something.
//! https://html.spec.whatwg.org/multipage/browsers.html#concept-origin
//!
//! Documents from the web have a scheme, a host and a port. Every other
//! document has an opaque origin. It is written as "null" and equals only
//! itself, so its text never says whether two origins are the same.
//!
//! A sandbox takes the origin of a document from the web. The new, opaque
//! origin remembers the server that the document came from. That keeps the
//! limits of the document: a page from a secure address still loads nothing
//! over insecure ones. It never gives access to anything.

use super::HttpUrl;
use crate::navigation::Location;
use std::fmt;
use std::sync::{atomic::{AtomicU64, Ordering}, OnceLock};

#[derive(Clone, Debug)]
pub struct Origin(Kind);

#[derive(Clone, Debug)]
enum Kind {
    Tuple(Server),
    /// The process that made it, and its number there.
    Opaque { maker: u64, id: u64, server: Option<Server> },
}

#[derive(Clone, Debug)]
struct Server { secure: bool, host: String, port: u16 }

crate::wire::wire!(struct Origin(kind));
crate::wire::wire!(enum Kind { Tuple(server), Opaque { maker, id, server } });
crate::wire::wire!(struct Server { secure, host, port });

impl Server {
    fn parts(&self) -> Parts<'_> {
        Parts { secure: self.secure, host: &self.host, port: self.port }
    }
}

/// The three parts that are compared, borrowed from an address or an origin.
#[derive(Clone, Copy)]
pub(crate) struct Parts<'a> {
    pub secure: bool,
    pub host: &'a str,
    pub port: u16,
}

impl Parts<'_> {
    pub(super) fn same(self, other: Parts<'_>) -> bool {
        self.secure == other.secure
            && self.port == other.port
            && self.host.eq_ignore_ascii_case(other.host)
    }
}

impl fmt::Display for Parts<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(if self.secure { "https://" } else { "http://" })?;
        if self.host.contains(':') {
            write!(out, "[{}]", self.host)?;
        } else {
            out.write_str(self.host)?;
        }
        if self.port != super::default_port(self.secure) {
            write!(out, ":{}", self.port)?;
        }
        Ok(())
    }
}

/// A random number of this process. Pages in two processes count their origins
/// from the same start, and those must not be taken for one another.
fn maker() -> u64 {
    static MAKER: OnceLock<u64> = OnceLock::new();
    *MAKER.get_or_init(|| {
        let mut bytes = [0; 8];
        crate::random::fill(&mut bytes).expect("the system gives random bytes");
        u64::from_le_bytes(bytes)
    })
}

impl Origin {
    pub(crate) fn tuple(secure: bool, host: &str, port: u16) -> Self {
        Self(Kind::Tuple(Server { secure, host: host.to_owned(), port }))
    }

    /// A new origin that no other document has.
    pub(crate) fn opaque() -> Self {
        Self::unique(None)
    }

    fn unique(server: Option<Server>) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(Kind::Opaque { maker: maker(), id: NEXT.fetch_add(1, Ordering::Relaxed), server })
    }

    /// The origin of a document from `location` in a sandbox that does not
    /// allow it to keep its own.
    pub(crate) fn sandboxed(location: &Location) -> Self {
        Self::unique(location.url.as_ref()
            .map(|url| Server { secure: url.secure, host: url.host.clone(), port: url.port }))
    }

    /// The origin that a document gets when it is loaded from `location`.
    /// Local files and the home page have no web address. Two loads of the
    /// same file do not trust each other.
    pub(crate) fn of(location: &Location) -> Self {
        location.url.as_ref().map_or_else(Self::opaque, HttpUrl::origin)
    }

    /// Whether a document from `location` can have this origin. `sandboxed`
    /// says whether a sandbox takes its own.
    pub(crate) fn may_be_of(&self, location: &Location, sandboxed: bool) -> bool {
        match (self.server(), &location.url) {
            (Some(server), Some(url)) => self.is_opaque() == sandboxed && server.parts().same(url.parts()),
            (None, None) => true,
            _ => false,
        }
    }

    pub(crate) fn parts(&self) -> Option<Parts<'_>> {
        match &self.0 {
            Kind::Tuple(server) => Some(server.parts()),
            Kind::Opaque { .. } => None,
        }
    }

    fn server(&self) -> Option<&Server> {
        match &self.0 {
            Kind::Tuple(server) => Some(server),
            Kind::Opaque { server, .. } => server.as_ref(),
        }
    }

    pub(crate) fn is_opaque(&self) -> bool {
        self.parts().is_none()
    }

    /// Whether a document from `url` would have this origin.
    pub(crate) fn owns(&self, url: &HttpUrl) -> bool {
        self.parts().is_some_and(|parts| parts.same(url.parts()))
    }

    /// Whether this origin and `url` belong to one site.
    /// https://html.spec.whatwg.org/multipage/browsers.html#same-site
    pub(crate) fn same_site(&self, url: &HttpUrl) -> bool {
        self.parts().is_some_and(|parts| crate::cookies::one_site(parts, url.parts()))
    }

    /// Whether the document came over a secure connection, with or without
    /// a sandbox. Such a document loads nothing over insecure ones.
    pub(crate) fn is_secure(&self) -> bool {
        self.server().is_some_and(|server| server.secure)
    }

    /// Whether the document came from the server of `url`, with or without a
    /// sandbox. This only limits where a document loads from. Whether it may
    /// use the server's cookies or read its answers is up to `owns`.
    pub(crate) fn came_from(&self, url: &HttpUrl) -> bool {
        self.server().is_some_and(|server| server.parts().same(url.parts()))
    }

    /// The bytes that the value holds outside of itself.
    pub(crate) fn bytes(&self) -> usize {
        self.server().map_or(0, |server| server.host.capacity())
    }
}

impl PartialEq for Origin {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Kind::Opaque { maker, id, .. }, Kind::Opaque { maker: other, id: number, .. }) => (maker, id) == (other, number),
            _ => self.parts().zip(other.parts()).is_some_and(|(own, other)| own.same(other)),
        }
    }
}

impl Eq for Origin {}

impl fmt::Display for Origin {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.parts() {
            Some(parts) => parts.fmt(out),
            None => out.write_str("null"),
        }
    }
}

#[cfg(test)]
#[path = "origin_tests.rs"]
mod tests;
