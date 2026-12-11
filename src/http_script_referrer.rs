//! Same-origin Window Fetch referrer production from an owned document or Request URL.
use super::{append_request_field, checked_host};
use crate::url::HttpUrl;
use std::fmt::Write as _;

#[derive(Clone, Copy)]
pub(crate) enum Policy {
    None,
    Origin,
    Full,
}

impl Policy {
    pub(crate) fn parse(value: &str) -> Option<Self> {
        // Only the same-origin consequence of each policy is admitted here.
        match value {
            "no-referrer" => Some(Self::None),
            "origin" | "strict-origin" => Some(Self::Origin),
            "same-origin" | "origin-when-cross-origin" | "strict-origin-when-cross-origin"
            | "no-referrer-when-downgrade" | "unsafe-url" => Some(Self::Full),
            _ => None,
        }
    }
}

pub(crate) struct Spec {
    policy: Policy,
    // The explicit source has already been parsed by Request admission.
    // None selects the captured Window document URL.
    explicit_url: Option<String>,
}

impl Spec {
    pub(crate) fn from_request(policy: Policy, mut referrer: String) -> Self {
        if referrer == "about:client" {
            return Self { policy, explicit_url: None };
        }
        if let Some(fragment) = referrer.find('#') {
            referrer.truncate(fragment);
        }
        if let Some((scheme, rest)) = referrer.split_once("://") {
            let authority = rest.split(['/', '?']).next().unwrap_or("");
            if let Some(credentials_end) = authority.rfind('@') {
                let start = scheme.len() + 3;
                referrer.drain(start..=start + credentials_end);
            }
        }
        Self { policy, explicit_url: Some(referrer) }
    }

    pub(crate) fn owned_bytes(&self) -> usize {
        self.explicit_url.as_ref().map_or(0, String::capacity)
    }

    pub(super) fn hops<'a>(&'a self, owner: &'a HttpUrl) -> Hops<'a> {
        Hops { owner, explicit_url: self.explicit_url.as_deref(), remaining: self.policy }
    }
}

pub(super) struct Hops<'a> {
    owner: &'a HttpUrl,
    explicit_url: Option<&'a str>,
    remaining: Policy,
}

impl Hops<'_> {
    pub(super) fn redirect(&mut self, fields: &[(String, String)]) {
        let policy = fields.iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("referrer-policy"))
            .flat_map(|(_, value)| value.split(','))
            .filter_map(|value| Policy::parse(value.trim_matches([' ', '\t'])))
            .next_back();
        if let Some(policy) = policy {
            self.remaining = match (self.remaining, policy) {
                (Policy::None, _) | (_, Policy::None) => Policy::None,
                (Policy::Origin, _) | (_, Policy::Origin) => Policy::Origin,
                (Policy::Full, Policy::Full) => Policy::Full,
            };
        }
    }

    pub(super) fn append(&mut self, target: &HttpUrl, request: &mut String) -> Result<(), String> {
        // Scheme is part of origin identity, including when the target is HTTP
        // loopback. Leaving the source origin permanently suppresses the field.
        if !self.owner.same_origin(target) {
            self.remaining = Policy::None;
        }
        if matches!(self.remaining, Policy::None) {
            return Ok(());
        }
        let authority = checked_host(self.owner)?;
        let scheme = if self.owner.secure { "https://" } else { "http://" };
        let root_len = scheme.len() + authority.len() + 1;
        // A serialized Request URL must match the actual captured origin.
        // The leading slash prevents prefix matches against a different host or port.
        if let Some(explicit) = self.explicit_url {
            let same_origin = explicit.strip_prefix(scheme)
                .and_then(|url| url.strip_prefix(authority.as_str()))
                .is_some_and(|path| path.starts_with('/'));
            if !same_origin {
                self.remaining = Policy::None;
                return Ok(());
            }
            if explicit.len() <= 4096 && matches!(self.remaining, Policy::Full) {
                return append_request_field(request, "Referer", explicit);
            }
            self.remaining = Policy::Origin;
        }
        // Parser-produced paths and queries are ASCII after percent encoding.
        let full_len = root_len - 1 + self.owner.path.len()
            + self.owner.query.as_ref().map_or(0, |query| 1 + query.len());
        if full_len > 4096 {
            self.remaining = Policy::Origin;
        }
        let use_path = matches!(self.remaining, Policy::Full);
        let mut value = String::new();
        value.try_reserve_exact(if use_path { full_len } else { root_len })
            .map_err(|_| "Could not reserve the HTTP referrer field.")?;
        if use_path {
            write!(value, "{scheme}{authority}{}", self.owner.path).unwrap();
            if let Some(query) = &self.owner.query {
                write!(value, "?{query}").unwrap();
            }
        } else {
            write!(value, "{scheme}{authority}/").unwrap();
        }
        append_request_field(request, "Referer", &value)
    }
}

#[cfg(test)]
mod tests {
    use super::{Hops, Policy, Spec};
    use crate::url::{HttpUrl, parse};

    fn wire(state: &mut Hops<'_>, target: &HttpUrl) -> String {
        let mut request = "GET / HTTP/1.1\r\n\r\n".to_owned();
        state.append(target, &mut request).unwrap();
        request
    }

    #[test]
    fn script_referrer_uses_owned_source_and_leaves_fragment_out() {
        let (owner, _) = parse("https://[::1]:8443/doc?owner=one#private").unwrap();
        let spec = Spec::from_request(Policy::Full,
            "https://name:secret@[::1]:8443/chosen?value=%0D%0A#private".into());
        let target = owner.resolve("/next").unwrap().0;
        let value = wire(&mut spec.hops(&owner), &target);
        assert!(value.contains("\r\nReferer: https://[::1]:8443/chosen?value=%0D%0A\r\n"));
        assert!(!value.contains("private") && !value.contains("owner=one") && !value.contains("secret"));
        let spec = Spec::from_request(Policy::Full, "https://[::1]:84430/path".into());
        assert!(!wire(&mut spec.hops(&owner), &target).contains("Referer:"));
    }

    #[test]
    fn script_referrer_redirect_uses_last_recognized_policy_and_cannot_restore_detail() {
        let (owner, _) = parse("http://example.test/doc?first=1").unwrap();
        let target = owner.resolve("/next").unwrap().0;
        let spec = Spec { policy: Policy::Full, explicit_url: None };
        let mut state = spec.hops(&owner);
        state.redirect(&[("Referrer-Policy".into(), "future-token, ,".into())]);
        assert!(wire(&mut state, &target).contains("Referer: http://example.test/doc?first=1\r\n"));
        state.redirect(&[
            ("referrer-policy".into(), "no-referrer, unsafe-url".into()),
            ("referrer-policy".into(), " origin, unrecognized ".into()),
        ]);
        assert!(wire(&mut state, &target).contains("Referer: http://example.test/\r\n"));
        state.redirect(&[("referrer-policy".into(), "unsafe-url".into())]);
        assert!(wire(&mut state, &target).contains("Referer: http://example.test/\r\n"));
        state.redirect(&[("referrer-policy".into(), "no-referrer".into())]);
        state.redirect(&[("referrer-policy".into(), "unsafe-url".into())]);
        assert!(!wire(&mut state, &target).contains("Referer:"));
    }

    #[test]
    fn script_referrer_never_sends_to_plain_http_or_foreign_origins_after_https() {
        let (owner, _) = parse("https://127.0.0.1:8080/doc?private=1").unwrap();
        let spec = Spec { policy: Policy::Full, explicit_url: None };
        for destination in ["http://127.0.0.1:8080/loopback", "https://127.0.0.1:8443/foreign"] {
            let (destination, _) = parse(destination).unwrap();
            let mut state = spec.hops(&owner);
            assert!(!wire(&mut state, &destination).contains("Referer:"));
            state.redirect(&[("referrer-policy".into(), "unsafe-url".into())]);
            assert!(!wire(&mut state, &owner).contains("Referer:"));
        }
    }

    #[test]
    fn script_referrer_over_4096_serialized_units_uses_origin() {
        let origin = "http://example.test/";
        let path = "a".repeat(4096 - origin.len());
        let (owner, _) = parse(&format!("{origin}{path}")).unwrap();
        let spec = Spec { policy: Policy::Full, explicit_url: None };
        let value = wire(&mut spec.hops(&owner), &owner);
        assert!(value.contains(&format!("Referer: {origin}{path}\r\n")));
        let (owner, _) = parse(&format!("{origin}{path}?")).unwrap();
        let value = wire(&mut spec.hops(&owner), &owner);
        assert!(value.contains(&format!("Referer: {origin}\r\n")));
    }
}
