//! Window Fetch referrer production from an owned document or Request URL.
use super::{append_request_field, checked_host};
use crate::url::HttpUrl;
use std::fmt::Write as _;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Policy {
    NoReferrer,
    NoReferrerWhenDowngrade,
    Origin,
    OriginWhenCrossOrigin,
    SameOrigin,
    StrictOrigin,
    StrictOriginWhenCrossOrigin,
    UnsafeUrl,
}

impl Policy {
    const KEYWORDS: [(&'static str, Self); 8] = [
        ("no-referrer", Self::NoReferrer),
        ("no-referrer-when-downgrade", Self::NoReferrerWhenDowngrade),
        ("origin", Self::Origin),
        ("origin-when-cross-origin", Self::OriginWhenCrossOrigin),
        ("same-origin", Self::SameOrigin),
        ("strict-origin", Self::StrictOrigin),
        ("strict-origin-when-cross-origin", Self::StrictOriginWhenCrossOrigin),
        ("unsafe-url", Self::UnsafeUrl),
    ];

    pub(crate) fn parse(value: &str) -> Option<Self> {
        Self::KEYWORDS.into_iter().find_map(|(keyword, policy)| (value == keyword).then_some(policy))
    }

    /// The state of a `referrerpolicy` attribute. An unknown value has none.
    pub(crate) fn from_attribute(value: &str) -> Option<Self> {
        Self::KEYWORDS.into_iter().find_map(|(keyword, policy)| value.eq_ignore_ascii_case(keyword).then_some(policy))
    }

    pub(crate) fn from_meta_content(value: &str) -> Option<Self> {
        let legacy = [
            ("never", Self::NoReferrer),
            ("default", Self::StrictOriginWhenCrossOrigin),
            ("always", Self::UnsafeUrl),
            ("origin-when-crossorigin", Self::OriginWhenCrossOrigin),
        ];
        Self::KEYWORDS.into_iter().chain(legacy)
            .find_map(|(keyword, policy)| value.eq_ignore_ascii_case(keyword).then_some(policy))
    }

    pub(crate) fn from_headers(fields: &[(String, String)]) -> Option<Self> {
        fields.iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("referrer-policy"))
            .flat_map(|(_, value)| super::comma_separated_field_members(value))
            .filter_map(|value| {
                let token = value.trim_matches([' ', '\t']);
                Self::KEYWORDS.into_iter()
                    .find_map(|(keyword, policy)| token.eq_ignore_ascii_case(keyword).then_some(policy))
            })
            .last()
    }

    fn same_origin_detail(self) -> Detail {
        match self {
            Self::NoReferrer => Detail::Omit,
            Self::Origin | Self::StrictOrigin => Detail::Origin,
            _ => Detail::Full,
        }
    }

    // Both source and destination have already been constrained to HTTPS.
    fn secure_foreign_detail(self) -> Detail {
        match self {
            Self::NoReferrer | Self::SameOrigin => Detail::Omit,
            Self::Origin | Self::StrictOrigin | Self::OriginWhenCrossOrigin
            | Self::StrictOriginWhenCrossOrigin => Detail::Origin,
            Self::NoReferrerWhenDowngrade | Self::UnsafeUrl => Detail::Full,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Detail {
    Omit,
    Origin,
    Full,
}

#[derive(Clone)]
pub(crate) struct Spec {
    policy: Policy,
    source_authority: SourceAuthority,
    // The explicit source has already been parsed by Request admission.
    // None selects the captured Window document URL.
    explicit_url: Option<String>,
}

#[derive(Clone, Copy)]
enum SourceAuthority {
    SameOrigin,
    // Captured from the native source, either through the Document's effective
    // policy or through a matching initiating document's Request policy.
    SecureSource,
}

#[cfg(test)]
mod bytes {
    use super::*;
    use crate::wire::wire;
    wire!(struct Spec { policy, source_authority, explicit_url });
    wire!(enum SourceAuthority { SameOrigin, SecureSource });
}

impl Spec {
    pub(crate) fn from_request(policy: Policy, mut referrer: String) -> Self {
        if referrer == "about:client" {
            return Self { policy, source_authority: SourceAuthority::SameOrigin, explicit_url: None };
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
        Self { policy, source_authority: SourceAuthority::SameOrigin, explicit_url: Some(referrer) }
    }

    pub(crate) fn from_secure_document(policy: Policy) -> Self {
        Self {
            policy,
            source_authority: SourceAuthority::SecureSource,
            explicit_url: None,
        }
    }

    pub(crate) fn from_secure_request(policy: Policy, referrer: String) -> Self {
        let mut spec = Self::from_request(policy, referrer);
        spec.source_authority = SourceAuthority::SecureSource;
        spec
    }

    pub(crate) fn owned_bytes(&self) -> usize {
        self.explicit_url.as_ref().map_or(0, String::capacity)
    }

    pub(crate) fn hops<'a>(&'a self, owner: &'a HttpUrl) -> Hops<'a> {
        Hops {
            owner,
            explicit_url: self.explicit_url.as_deref(),
            authorized_policy: match self.source_authority {
                SourceAuthority::SameOrigin => None,
                SourceAuthority::SecureSource => Some(self.policy),
            },
            policy: self.policy,
            remaining: self.policy.same_origin_detail(),
        }
    }
}

pub(crate) struct Hops<'a> {
    owner: &'a HttpUrl,
    explicit_url: Option<&'a str>,
    authorized_policy: Option<Policy>,
    policy: Policy,
    remaining: Detail,
}

impl Hops<'_> {
    pub(super) fn redirect(&mut self, fields: &[(String, String)]) {
        if let Some(policy) = Policy::from_headers(fields) {
            self.policy = policy;
            self.remaining = self.remaining.min(policy.same_origin_detail());
        }
    }

    pub(super) fn append(&mut self, target: &HttpUrl, request: &mut String) -> Result<(), String> {
        // An unsecured hop cannot use a secure source, including on loopback.
        // The captured source grant and the current redirect policy can each
        // lower the detail. Neither can restore detail lost on a previous hop.
        if !self.owner.same_origin(target) {
            let ceiling = match self.authorized_policy {
                Some(policy) if self.owner.secure && target.secure =>
                    policy.secure_foreign_detail().min(self.policy.secure_foreign_detail()),
                _ => Detail::Omit,
            };
            self.remaining = self.remaining.min(ceiling);
        }
        if matches!(self.remaining, Detail::Omit) {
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
                self.remaining = Detail::Omit;
                return Ok(());
            }
            if explicit.len() <= 4096 && matches!(self.remaining, Detail::Full) {
                return append_request_field(request, "Referer", explicit);
            }
            self.remaining = Detail::Origin;
        }
        // Parser-produced paths and queries are ASCII after percent encoding.
        let full_len = root_len - 1 + self.owner.path.len()
            + self.owner.query.as_ref().map_or(0, |query| 1 + query.len());
        if full_len > 4096 {
            self.remaining = Detail::Origin;
        }
        let use_path = matches!(self.remaining, Detail::Full);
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
    fn script_referrer_header_keeps_the_last_exact_policy() {
        assert_eq!(Policy::from_headers(&[
            ("Referrer-Policy".into(), "origin, no-referrer".into()),
            ("other".into(), "unsafe-url".into()),
            ("referrer-policy".into(), " , strict-origin, origin-when-cross-origin, FUTURE".into()),
        ]), Some(Policy::OriginWhenCrossOrigin));
        assert_eq!(Policy::from_headers(&[
            ("referrer-policy".into(), " '' , , ORIGIN, future ".into()),
        ]), Some(Policy::Origin));
        assert_eq!(Policy::from_headers(&[
            ("Referrer-Policy".into(), r#""future, no-referrer, token""#.into()),
        ]), None);
        assert_eq!(Policy::from_headers(&[
            ("Referrer-Policy".into(), r#"same-origin, "x\", no-referrer, extension", strict-origin"#.into()),
        ]), Some(Policy::StrictOrigin));
        assert_ne!(Policy::parse("origin"), Policy::parse("strict-origin"));
        assert_ne!(Policy::parse("same-origin"), Policy::parse("strict-origin-when-cross-origin"));
    }

    #[test]
    fn script_referrer_header_ascii_case_preserves_no_referrer_privacy() {
        let policy = Policy::from_headers(&[("Referrer-Policy".into(), "NO-REFERRER".into())]);
        assert_eq!(policy, Some(Policy::NoReferrer));
        let (owner, _) = parse("https://owner.test/private?secret=1").unwrap();
        let target = owner.resolve("/next").unwrap().0;
        let fallback = Spec::from_secure_document(Policy::StrictOriginWhenCrossOrigin);
        assert!(wire(&mut fallback.hops(&owner), &target).contains("Referer: https://owner.test/private?secret=1"));
        let spec = Spec::from_secure_document(policy.unwrap_or(Policy::StrictOriginWhenCrossOrigin));
        assert!(!wire(&mut spec.hops(&owner), &target).contains("Referer:"));
        assert_eq!(Policy::parse("NO-REFERRER"), None, "Request dictionary values remain exact");
    }

    #[test]
    fn script_referrer_uses_owned_source_and_leaves_fragment_out() {
        let (owner, _) = parse("https://[::1]:8443/doc?owner=one#private").unwrap();
        let spec = Spec::from_request(Policy::UnsafeUrl,
            "https://name:secret@[::1]:8443/chosen?value=%0D%0A#private".into());
        let target = owner.resolve("/next").unwrap().0;
        let value = wire(&mut spec.hops(&owner), &target);
        assert!(value.contains("\r\nReferer: https://[::1]:8443/chosen?value=%0D%0A\r\n"));
        assert!(!value.contains("private") && !value.contains("owner=one") && !value.contains("secret"));
        let spec = Spec::from_request(Policy::UnsafeUrl, "https://[::1]:84430/path".into());
        assert!(!wire(&mut spec.hops(&owner), &target).contains("Referer:"));
    }

    #[test]
    fn script_referrer_redirect_uses_last_recognized_policy_and_cannot_restore_detail() {
        let (owner, _) = parse("http://example.test/doc?first=1").unwrap();
        let target = owner.resolve("/next").unwrap().0;
        let spec = Spec::from_request(Policy::UnsafeUrl, "about:client".into());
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
        let spec = Spec::from_request(Policy::UnsafeUrl, "about:client".into());
        for destination in ["http://127.0.0.1:8080/loopback", "https://127.0.0.1:8443/foreign"] {
            let (destination, _) = parse(destination).unwrap();
            let mut state = spec.hops(&owner);
            assert!(!wire(&mut state, &destination).contains("Referer:"));
            state.redirect(&[("referrer-policy".into(), "unsafe-url".into())]);
            assert!(!wire(&mut state, &owner).contains("Referer:"));
        }
    }

    #[test]
    fn script_referrer_secure_document_grant_remains_origin_only_and_cannot_resume_after_omission() {
        let (owner, _) = parse("https://127.0.0.1:8443/doc?private=1").unwrap();
        let (foreign, _) = parse("https://127.0.0.1:9443/foreign").unwrap();
        let (plain, _) = parse("http://127.0.0.1:9443/loopback").unwrap();
        for policy in [Policy::Origin, Policy::StrictOrigin] {
            let spec = Spec::from_secure_document(policy);
            let mut state = spec.hops(&owner);
            for target in [&owner, &foreign] {
                let request = wire(&mut state, target);
                assert!(request.contains("\r\nReferer: https://127.0.0.1:8443/\r\n"));
                assert!(!request.contains("private"));
                state.redirect(&[("Referrer-Policy".into(), "unsafe-url".into())]);
            }
            assert!(!wire(&mut state, &plain).contains("Referer:"));
            assert!(!wire(&mut state, &foreign).contains("Referer:"));
            let mut state = spec.hops(&owner);
            state.redirect(&[("Referrer-Policy".into(), "same-origin".into())]);
            assert!(!wire(&mut state, &foreign).contains("Referer:"));
            state.redirect(&[("Referrer-Policy".into(), "unsafe-url".into())]);
            assert!(!wire(&mut state, &owner).contains("Referer:"));
        }
        let request = Spec::from_request(Policy::Origin, "about:client".into());
        assert!(!wire(&mut request.hops(&owner), &foreign).contains("Referer:"));
    }

    #[test]
    fn script_referrer_resolves_the_secure_document_keyword_and_redirect_together() {
        let (owner, _) = parse("https://owner.test/doc?data=one#fragment").unwrap();
        let (foreign, _) = parse("https://other.test/read").unwrap();
        let (plain, _) = parse("http://127.0.0.1/read").unwrap();
        let origin = "\r\nReferer: https://owner.test/\r\n";
        let full = "\r\nReferer: https://owner.test/doc?data=one\r\n";
        for (policy, local, cross) in [
            (Policy::NoReferrer, None, None),
            (Policy::NoReferrerWhenDowngrade, Some(full), Some(full)),
            (Policy::Origin, Some(origin), Some(origin)),
            (Policy::OriginWhenCrossOrigin, Some(full), Some(origin)),
            (Policy::SameOrigin, Some(full), None),
            (Policy::StrictOrigin, Some(origin), Some(origin)),
            (Policy::StrictOriginWhenCrossOrigin, Some(full), Some(origin)),
            (Policy::UnsafeUrl, Some(full), Some(full)),
        ] {
            let spec = Spec::from_secure_document(policy);
            let mut state = spec.hops(&owner);
            for (target, expected) in [(&owner, local), (&foreign, cross), (&owner, cross)] {
                let request = wire(&mut state, target);
                assert_eq!(request.contains("Referer:"), expected.is_some(), "{policy:?}");
                if let Some(value) = expected {
                    assert!(request.contains(value), "{policy:?}: {request}");
                }
                state.redirect(&[("Referrer-Policy".into(), "future-token".into())]);
            }
            let mut state = spec.hops(&owner);
            state.redirect(&[("Referrer-Policy".into(), "unsafe-url".into())]);
            let request = wire(&mut state, &foreign);
            assert_eq!(request.contains("Referer:"), cross.is_some(), "{policy:?}");
            if let Some(value) = cross {
                assert!(request.contains(value), "{policy:?}: {request}");
            }
            assert!(!wire(&mut state, &plain).contains("Referer:"));
            assert!(!wire(&mut state, &foreign).contains("Referer:"));
        }
        let spec = Spec::from_secure_document(Policy::UnsafeUrl);
        let mut state = spec.hops(&owner);
        state.redirect(&[("Referrer-Policy".into(), "strict-origin-when-cross-origin".into())]);
        assert!(wire(&mut state, &foreign).contains(origin));
        state.redirect(&[("Referrer-Policy".into(), "unsafe-url".into())]);
        assert!(wire(&mut state, &owner).contains(origin));
    }

    #[test]
    fn script_referrer_secure_request_checks_the_selected_url_before_wire() {
        let (owner, _) = parse("https://owner.test/document?private=1").unwrap();
        let (foreign, _) = parse("https://other.test/read").unwrap();
        let chosen = "https://name:secret@owner.test/selected?visible=1#fragment";
        let spec = Spec::from_secure_request(Policy::UnsafeUrl, chosen.into());
        let value = wire(&mut spec.hops(&owner), &foreign);
        assert!(value.contains("\r\nReferer: https://owner.test/selected?visible=1\r\n"));
        assert!(!value.contains("secret") && !value.contains("private") && !value.contains("fragment"));

        let spec = Spec::from_secure_request(Policy::Origin, chosen.into());
        assert!(wire(&mut spec.hops(&owner), &foreign).contains("\r\nReferer: https://owner.test/\r\n"));
        let spec = Spec::from_secure_request(Policy::UnsafeUrl, "https://different.test/private".into());
        assert!(!wire(&mut spec.hops(&owner), &foreign).contains("Referer:"));
    }

    #[test]
    fn script_referrer_over_4096_serialized_units_uses_origin() {
        let origin = "http://example.test/";
        let path = "a".repeat(4096 - origin.len());
        let (owner, _) = parse(&format!("{origin}{path}")).unwrap();
        let spec = Spec::from_request(Policy::UnsafeUrl, "about:client".into());
        let value = wire(&mut spec.hops(&owner), &owner);
        assert!(value.contains(&format!("Referer: {origin}{path}\r\n")));
        let (owner, _) = parse(&format!("{origin}{path}?")).unwrap();
        let value = wire(&mut spec.hops(&owner), &owner);
        assert!(value.contains(&format!("Referer: {origin}\r\n")));
    }
}
