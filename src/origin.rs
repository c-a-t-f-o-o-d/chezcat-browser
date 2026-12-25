//! The origin of a document: who it is when a page asks to touch something.
//! https://html.spec.whatwg.org/multipage/browsers.html#concept-origin
//!
//! Documents from the web have a scheme, a host and a port. Every other
//! document has an opaque origin. It is written as "null" and equals only
//! itself, so its text never says whether two origins are the same.

use super::HttpUrl;
use crate::navigation::Location;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Debug)]
pub struct Origin(Kind);

#[derive(Clone, Debug)]
enum Kind {
    Tuple { secure: bool, host: String, port: u16 },
    Opaque(u64),
}

/// The three parts that are compared, borrowed from an address or an origin.
#[derive(Clone, Copy)]
pub(super) struct Parts<'a> {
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

impl Origin {
    pub(crate) fn tuple(secure: bool, host: &str, port: u16) -> Self {
        Self(Kind::Tuple { secure, host: host.to_owned(), port })
    }

    /// A new origin that no other document has.
    pub(crate) fn opaque() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(Kind::Opaque(NEXT.fetch_add(1, Ordering::Relaxed)))
    }

    /// The origin that a document gets when it is loaded from `location`.
    /// Local files and the home page have no web address. Two loads of the
    /// same file do not trust each other.
    pub(crate) fn of(location: &Location) -> Self {
        location.url.as_ref().map_or_else(Self::opaque, HttpUrl::origin)
    }

    fn parts(&self) -> Option<Parts<'_>> {
        match &self.0 {
            Kind::Tuple { secure, host, port } => Some(Parts { secure: *secure, host, port: *port }),
            Kind::Opaque(_) => None,
        }
    }

    #[cfg(test)]
    pub(crate) fn is_opaque(&self) -> bool {
        self.parts().is_none()
    }

    /// Whether a document from `url` would have this origin.
    pub(crate) fn owns(&self, url: &HttpUrl) -> bool {
        self.parts().is_some_and(|parts| parts.same(url.parts()))
    }

    /// The bytes that the value holds outside of itself.
    pub(crate) fn bytes(&self) -> usize {
        match &self.0 {
            Kind::Tuple { host, .. } => host.capacity(),
            Kind::Opaque(_) => 0,
        }
    }
}

impl PartialEq for Origin {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Kind::Opaque(own), Kind::Opaque(other)) => own == other,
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
