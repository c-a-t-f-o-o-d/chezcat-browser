//! Conservative, host-only matching for explicit password save/fill actions.
//!
//! This module never mutates a document, dispatches events, accesses the vault,
//! or establishes a user gesture. The caller supplies visible layout nodes and
//! a native user-submission decision. Script submission alone is not authority.
//! Only an unambiguous HTTPS, same-origin POST form is eligible in this version.

use crate::forms::{Forms, Kind, Submission};
use crate::html::{Document, Namespace, NodeKind};
use crate::navigation::{self, Location};
use std::collections::BTreeSet;

/// No Debug/Clone: a pending save must not leak through diagnostics or copies.
pub struct Candidate {
    pub origin: String,
    pub username: String,
    secret: Vec<u8>,
}

/// The user typed it into the page. It crosses to the window once, to be saved.
#[cfg(test)]
impl crate::wire::Wire for Candidate {
    fn write(&self, out: &mut crate::wire::Output) {
        let Self { origin, username, secret } = self;
        for text in [origin, username] { text.write(out); }
        secret.write(out);
    }
    fn read(input: &mut crate::wire::Input<'_>) -> Result<Self, crate::wire::Broken> {
        let (origin, username) = (String::read(input)?, String::read(input)?);
        Ok(Self { origin, username, secret: String::read(input)?.into_bytes() })
    }
    fn any(pick: &mut crate::wire::Pick) -> Self {
        Self { origin: String::any(pick), username: String::any(pick), secret: String::any(pick).into_bytes() }
    }
}

impl Candidate {
    pub fn password(&self) -> &str {
        std::str::from_utf8(&self.secret).expect("captured UTF-8 password")
    }
}

impl Drop for Candidate {
    fn drop(&mut self) {
        crate::password_store::erase_vec(&mut self.secret);
    }
}

#[derive(PartialEq, Eq)]
pub struct FormTarget {
    pub origin: String,
    pub owner: usize,
    pub username_node: Option<usize>,
    pub password_node: usize,
    action: String,
    username_name: Option<String>,
    password_name: String,
    username_max_length: Option<usize>,
    username_email: bool,
    password_max_length: usize,
}

pub(crate) const NO_EXACT_VALUE: &str = "This form cannot accept a saved value exactly; nothing was filled.";

/// The password is necessarily empty; no secret snapshot is needed for filling.
/// Caller must also bind this target to its document/navigation generation.
pub struct FillTarget {
    pub form: FormTarget,
    pub username_before: String,
}

#[cfg(test)]
mod bytes {
    use super::*;
    use crate::wire::wire;
    wire!(struct FillTarget { form, username_before });
    wire!(struct FormTarget {
        origin, owner, username_node, password_node, action, username_name, password_name, username_max_length, username_email, password_max_length,
    });
}

impl FillTarget {
    /// Revalidate immediately before writing. After the caller writes a username
    /// and runs its input/change handlers, pass exactly that username as Some.
    /// A handler-supplied password or changed form/action invalidates the target.
    pub fn validate(
        &self,
        doc: &Document,
        forms: &Forms,
        visible_nodes: &[usize],
        current: &Location,
        base: &Location,
        expected_username: Option<&str>,
    ) -> Result<(), String> {
        let fresh = inspect(doc, forms, visible_nodes, current, base, self.form.owner, None)?;
        if fresh != self.form {
            return Err("The sign-in form changed. Choose the saved password again.".into());
        }
        check_submitter_destinations(doc, forms, current, base, self.form.owner, &self.form.origin)?;
        if !forms.controls[&self.form.password_node].value.chars.is_empty() {
            return Err("The password field is no longer empty; nothing was filled.".into());
        }
        let expected = expected_username.unwrap_or(&self.username_before);
        match self.form.username_node {
            Some(node) => {
                if !forms.controls[&node].value.chars.iter().copied().eq(expected.chars()) {
                    return Err("The username field changed; nothing was filled.".into());
                }
            }
            None if !expected.is_empty() => {
                return Err("This form has no matching username field.".into());
            }
            None => {}
        }
        Ok(())
    }
}

fn html_tag(doc: &Document, node: usize, expected: &str) -> bool {
    doc.nodes.get(node).is_some_and(|node| node.namespace == Namespace::Html
        && matches!(&node.kind, NodeKind::Element { tag, .. } if tag == expected))
}

fn autocomplete_blocked(doc: &Document, node: usize) -> bool {
    doc.attr(node, "autocomplete").is_some_and(|value| {
        value.split_ascii_whitespace().any(|token|
            token.eq_ignore_ascii_case("off") || token.eq_ignore_ascii_case("new-password"))
    })
}

struct TreeOrder {
    positions: Vec<usize>,
    blocked: Vec<bool>,
}

impl TreeOrder {
    fn read(doc: &Document) -> Result<Self, String> {
        if doc.nodes.is_empty() {
            return Err("This page has no sign-in form.".into());
        }
        let mut positions = vec![usize::MAX; doc.nodes.len()];
        let mut blocked = vec![false; doc.nodes.len()];
        let mut stack = vec![(0, false)];
        let mut position = 0;
        while let Some((node, inherited_block)) = stack.pop() {
            let element = doc.nodes.get(node).ok_or("The page tree is invalid.")?;
            if positions[node] != usize::MAX {
                return Err("The page tree has an ambiguous field identity.".into());
            }
            positions[node] = position;
            position += 1;
            blocked[node] = inherited_block || doc.attr(node, "hidden").is_some()
                || doc.attr(node, "inert").is_some();
            for &child in element.children.iter().rev() {
                stack.push((child, blocked[node]));
            }
        }
        Ok(Self { positions, blocked })
    }

    fn visible(&self, node: usize, visible_nodes: &[usize]) -> bool {
        self.positions.get(node).is_some_and(|position| *position != usize::MAX)
            && !self.blocked.get(node).copied().unwrap_or(true)
            && visible_nodes.contains(&node)
    }
}

fn secure_origin(location: &Location) -> Result<String, String> {
    if !location.url.as_ref().is_some_and(|url| url.secure) {
        return Err("Password form actions require an HTTPS page.".into());
    }
    crate::password_store::canonical_origin(&location.display())
}

/// The origin whose saved passwords a page with this address and policy may
/// have. A page whose sandbox took its origin has none, whatever its address
/// says. The window asks with its own address and policy.
pub(crate) fn saved_origin(policy: &crate::csp::PolicySet, current: &Location) -> Result<String, String> {
    if policy.document_origin(current)?.is_opaque() {
        return Err("The sandbox of this page keeps saved passwords away from it.".into());
    }
    secure_origin(current)
}

fn page_origin(doc: &Document, current: &Location) -> Result<String, String> {
    saved_origin(&doc.style_policy, current)
}

fn effective_action(
    doc: &Document,
    current: &Location,
    base: &Location,
    owner: usize,
    submitter: Option<usize>,
    origin: &str,
) -> Result<Location, String> {
    let attribute = |button_name, form_name| {
        submitter.and_then(|node| doc.attr(node, button_name))
            .or_else(|| doc.attr(owner, form_name))
    };
    if !attribute("formmethod", "method").unwrap_or("get").eq_ignore_ascii_case("post") {
        return Err("Password form actions require POST.".into());
    }
    if !attribute("formenctype", "enctype").unwrap_or("application/x-www-form-urlencoded")
        .eq_ignore_ascii_case("application/x-www-form-urlencoded") {
        return Err("This password form's encoding is not supported.".into());
    }
    let action = attribute("formaction", "action").unwrap_or("");
    let target = if action.is_empty() { current.clone() } else { navigation::resolve(action, base)? };
    if secure_origin(&target)? != origin {
        return Err("Password form actions must stay on this exact HTTPS origin.".into());
    }
    Ok(target)
}

fn check_submitter_destinations(
    doc: &Document,
    forms: &Forms,
    current: &Location,
    base: &Location,
    owner: usize,
    origin: &str,
) -> Result<(), String> {
    // An explicit fill happens before the user selects a submit button. Refuse
    // a form with a live button override that could send the secret elsewhere.
    for (&node, control) in &forms.controls {
        if control.owner == Some(owner) && !control.disabled
            && matches!(control.kind, Kind::Submit | Kind::Image) {
            effective_action(doc, current, base, owner, Some(node), origin)?;
        }
    }
    Ok(())
}

pub fn inspect(
    doc: &Document,
    forms: &Forms,
    visible_nodes: &[usize],
    current: &Location,
    base: &Location,
    owner: usize,
    submitter: Option<usize>,
) -> Result<FormTarget, String> {
    let origin = page_origin(doc, current)?;
    if !html_tag(doc, owner, "form") || autocomplete_blocked(doc, owner) {
        return Err("This form does not allow password saving or filling.".into());
    }
    if let Some(node) = submitter {
        if !forms.controls.get(&node).is_some_and(|control|
            control.owner == Some(owner) && !control.disabled
                && matches!(control.kind, Kind::Submit | Kind::Image)) {
            return Err("This sign-in form's submit button is no longer available.".into());
        }
    }
    let action = effective_action(doc, current, base, owner, submitter, &origin)?;
    let tree = TreeOrder::read(doc)?;
    if tree.positions[owner] == usize::MAX || tree.blocked[owner] {
        return Err("This sign-in form is hidden or disconnected.".into());
    }
    // Count every password input owned by the form, including hidden or readonly
    // alternatives. Password-change and confirmation forms stay unsupported.
    let password_nodes: Vec<_> = forms.controls.iter().filter_map(|(&node, control)| {
        (control.owner == Some(owner) && html_tag(doc, node, "input")
            && (control.password || doc.attr(node, "type").is_some_and(|value|
                value.eq_ignore_ascii_case("password")))).then_some(node)
    }).collect();
    if password_nodes.len() != 1 {
        return Err("Choose a form with exactly one password field.".into());
    }
    let password_node = password_nodes[0];
    let password = &forms.controls[&password_node];
    if !tree.visible(password_node, visible_nodes) || !password.editable()
        || password.kind != Kind::Text || !password.password || password.name.is_empty()
        || !doc.attr(password_node, "type").is_some_and(|value| value.eq_ignore_ascii_case("password"))
        || autocomplete_blocked(doc, password_node) {
        return Err("The password field is not an eligible visible sign-in field.".into());
    }
    let password_position = tree.positions[password_node];
    let username_nodes: Vec<_> = forms.controls.iter().filter_map(|(&node, control)| {
        if control.owner != Some(owner) || node == password_node || !html_tag(doc, node, "input")
            || !tree.visible(node, visible_nodes) || tree.positions[node] >= password_position {
            return None;
        }
        let input_type = doc.attr(node, "type").unwrap_or("text");
        (input_type.is_empty() || ["text", "email", "url", "tel", "search"].iter()
            .any(|kind| input_type.eq_ignore_ascii_case(kind))).then_some(node)
    }).collect();
    if username_nodes.len() > 1 {
        return Err("This form has more than one possible username field.".into());
    }
    let username_node = username_nodes.first().copied();
    if let Some(node) = username_node {
        let username = &forms.controls[&node];
        let input_type = doc.attr(node, "type").unwrap_or("text");
        let email = input_type.eq_ignore_ascii_case("email")
            && username.text_state == crate::forms::TextInputState::Email { multiple: false };
        if !username.editable() || username.kind != Kind::Text || username.password
            || username.name.is_empty() || autocomplete_blocked(doc, node)
            || !(input_type.is_empty() || input_type.eq_ignore_ascii_case("text") || email)
            || email && !username.value.chars.is_empty()
                && !crate::forms::email_address(&username.value.chars) {
            return Err("This username field is not supported for password saving or filling.".into());
        }
    }
    Ok(FormTarget {
        origin,
        owner,
        username_node,
        password_node,
        action: action.display(),
        username_name: username_node.map(|node| forms.controls[&node].name.clone()),
        password_name: password.name.clone(),
        username_max_length: username_node.map(|node| forms.controls[&node].max_length),
        username_email: username_node.is_some_and(|node|
            doc.attr(node, "type").is_some_and(|kind| kind.eq_ignore_ascii_case("email"))
                && forms.controls[&node].text_state == crate::forms::TextInputState::Email { multiple: false }),
        password_max_length: password.max_length,
    })
}

/// Call only after native validation, submit-event cancellation checks and CSP
/// approval. A successful Submission is borrowed without duplicating its body.
pub fn capture(
    doc: &Document,
    forms: &Forms,
    visible_nodes: &[usize],
    current: &Location,
    base: &Location,
    owner: usize,
    submitter: Option<usize>,
    submission: &Submission,
    user_initiated: bool,
) -> Option<Candidate> {
    if !user_initiated {
        return None;
    }
    let crate::http::Request::FormPost {
        body,
        encoding: crate::http::FormPostEncoding::UrlEncoded,
        ..
    } = &submission.request else {
        return None;
    };
    let target = inspect(doc, forms, visible_nodes, current, base, owner, submitter).ok()?;
    if secure_origin(&submission.location).ok()? != target.origin
        || submission.location.display() != target.action {
        return None;
    }
    let password = &forms.controls[&target.password_node].value.chars;
    if password.is_empty() || password.contains(&'\0')
        || !submitted_field_matches(body, &target.password_name, password)
    {
        return None;
    }
    let username = match (target.username_node, target.username_name.as_deref()) {
        (Some(node), Some(name)) => {
            let value = &forms.controls[&node].value;
            if !submitted_field_matches(body, name, &value.chars) {
                return None;
            }
            value.text()
        }
        _ => String::new(),
    };
    if username.contains('\0') || target.username_email && username.is_empty() {
        return None;
    }
    Some(Candidate { origin: target.origin, username, secret: password.iter().collect::<String>().into_bytes() })
}

// Only a unique matching entry can confirm the visible credential. Compare
// against the final URL-encoded POST without constructing a second secret.
fn submitted_field_matches(body: &[u8], name: &str, value: &[char]) -> bool {
    let Ok(encoded_name) = crate::forms::encode_query_component(name, body.len()) else {
        return false;
    };
    let mut fields = body.split(|byte| *byte == b'&').filter_map(|part| {
        part.strip_prefix(encoded_name.as_bytes()).filter(|entry| entry.first() == Some(&b'='))
    });
    let Some(mut field) = fields.next().map(|entry| entry.iter().copied()) else {
        return false;
    };
    if fields.next().is_some() {
        return false;
    }
    crate::forms::visit_encoded_form_entry("", value.iter().copied(), false, || Ok(()), |ch| {
        if field.next() == Some(ch as u8) {
            Ok(())
        } else {
            Err("Submitted credential did not match its native control.".into())
        }
    }).is_ok() && field.next().is_none()
}

pub(crate) fn displayed_fill_target(
    doc: &Document, forms: &Forms, visible_nodes: &[usize], current: &Location, base: &Location,
) -> Result<FillTarget, String> {
    let origin = page_origin(doc, current)?;
    let owners: BTreeSet<_> = forms.controls.iter().filter_map(|(&node, control)| {
        (control.password && control.editable() && visible_nodes.contains(&node))
            .then_some(control.owner).flatten()
    }).collect();
    if owners.len() != 1 { return Err("Choose a page with one unambiguous sign-in form.".into()); }
    let owner = *owners.iter().next().unwrap();
    let form = inspect(doc, forms, visible_nodes, current, base, owner, None)?;
    check_submitter_destinations(doc, forms, current, base, owner, &origin)?;
    if !forms.controls[&form.password_node].value.chars.is_empty() {
        return Err("The password field already contains text; it will not be overwritten.".into());
    }
    let username_before = form.username_node.map(|n| forms.controls[&n].value.text()).unwrap_or_default();
    Ok(FillTarget { form, username_before })
}

/// Whether a field with this limit takes a saved value without changing it.
pub(crate) fn fits(max_length: usize, value: &str) -> bool {
    let length = value.encode_utf16().count();
    length <= max_length
        && length <= crate::forms::MAX_VALUE_UNITS
        && !value.chars().any(|ch| matches!(ch, '\r' | '\n' | '\0'))
}

impl FillTarget {
    /// What the page needs of a record: the user name only when there is a
    /// field for it that does not have it yet. The password is not sent to a
    /// form that cannot take it.
    pub(crate) fn username_to_write(&self, username: &str, password: &str) -> Result<Option<String>, String> {
        let username = Some(username).filter(|name| self.form.username_node.is_some() && self.username_before != *name);
        if !fits(self.form.password_max_length, password)
            || username.is_some_and(|name| !self.form.username_max_length.is_some_and(|limit| fits(limit, name))) {
            return Err(NO_EXACT_VALUE.into());
        }
        Ok(username.map(str::to_owned))
    }

    pub(crate) fn matches_record(&self, origin: &str, username: &str) -> Result<(),String> {
        if crate::password_store::canonical_origin(origin)? != self.form.origin {
            return Err("This saved password belongs to a different origin.".into());
        }
        let username_fit: Result<(), String> = match self.form.username_max_length {
            Some(_) if !self.username_before.is_empty() && self.username_before != username =>
                Err("The form already contains a different username.".into()),
            Some(limit) if username.encode_utf16().count() > limit =>
                Err("This username does not fit the form field.".into()),
            None if !username.is_empty() => Err("This form has no matching username field.".into()),
            _ => Ok(()),
        };
        username_fit?;
        if self.form.username_email && !crate::forms::email_address(&username.chars().collect::<Vec<_>>()) {
            return Err("The saved username is not a valid single email address.".into());
        }
        Ok(())
    }
}

pub fn fill_target(
    doc: &Document, forms: &Forms, visible_nodes: &[usize], current: &Location, base: &Location,
    saved_origin: &str, saved_username: &str,
) -> Result<FillTarget, String> {
    // Preserve the existing early cross-origin refusal for the inline owner.
    if crate::password_store::canonical_origin(saved_origin)? != secure_origin(current)? {
        return Err("This saved password belongs to a different origin.".into());
    }
    let target = displayed_fill_target(doc, forms, visible_nodes, current, base)?;
    target.matches_record(saved_origin, saved_username)?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOGIN: &str = "<form id=f method=post action=/login><input id=u name=user autocomplete=username><input id=p name=pass type=password autocomplete=current-password><button id=b>Sign in</button></form>";

    struct Fixture {
        doc: Document,
        forms: Forms,
        visible: Vec<usize>,
        current: Location,
        base: Location,
    }

    impl Fixture {
        fn new(source: &str) -> Self {
            let doc = crate::html::parse(source);
            let forms = Forms::new(&doc);
            let visible = crate::layout::layout(&doc, 640).controls.iter()
                .filter(|control| control.width > 0 && control.height > 0)
                .map(|control| control.node).collect();
            let current = navigation::address("https://login.example.test/start", &Location::home()).unwrap();
            Self { doc, forms, visible, base: current.clone(), current }
        }

        fn node(&self, id: &str) -> usize {
            self.doc.nodes.iter().enumerate().find(|(node, _)| self.doc.attr(*node, "id") == Some(id)).unwrap().0
        }

        fn fill(&self, origin: &str, username: &str) -> Result<FillTarget, String> {
            fill_target(&self.doc, &self.forms, &self.visible, &self.current, &self.base, origin, username)
        }

        fn capture(&self, user_initiated: bool) -> Option<Candidate> {
            let owner = self.node("f");
            let submission = self.forms.submit_request(&self.doc, owner, None, &self.current, &self.base).ok()?;
            capture(&self.doc, &self.forms, &self.visible, &self.current, &self.base, owner, None, &submission, user_initiated)
        }
    }

    #[test]
    fn single_email_username_is_eligible_for_saved_passwords() {
        let source = LOGIN.replace("<input id=u", "<input type=email id=u");
        let mut fixture = Fixture::new(&source);
        let user = fixture.node("u");
        let password = fixture.node("p");
        fixture.forms.script_set_value(user, "alice@example.test").unwrap();
        assert!(fixture.fill("https://login.example.test", "alice@example.test").is_ok());
        assert!(fixture.fill("https://login.example.test", "not-an-email").is_err());
        assert!(Fixture::new(&source).fill("https://login.example.test", "not-an-email").is_err());
        fixture.forms.script_set_value(password, "correct secret").unwrap();
        let candidate = fixture.capture(true).expect("eligible email sign-in offer");
        assert_eq!(candidate.username, "alice@example.test");
        let mut empty = Fixture::new(&source);
        empty.forms.script_set_value(empty.node("p"), "secret").unwrap();
        assert!(empty.capture(true).is_none());
        assert!(empty.fill("https://login.example.test", "").is_err());
        let mut invalid = Fixture::new(&source);
        invalid.forms.script_set_value(invalid.node("u"), "not-an-email").unwrap();
        invalid.forms.script_set_value(invalid.node("p"), "secret").unwrap();
        assert!(invalid.capture(true).is_none());
        assert!(invalid.fill("https://login.example.test", "not-an-email").is_err());
        let multiple = LOGIN.replace("<input id=u", "<input type=email multiple id=u");
        let mut invalid = Fixture::new(&multiple);
        invalid.forms.script_set_value(invalid.node("u"), "alice@example.test").unwrap();
        invalid.forms.script_set_value(invalid.node("p"), "secret").unwrap();
        assert!(invalid.capture(true).is_none());
        assert!(invalid.fill("https://login.example.test", "alice@example.test").is_err());
    }

    #[test]
    fn capture_requires_native_https_same_origin_post_submission() {
        let mut fixture = Fixture::new(LOGIN);
        fixture.forms.script_set_value(fixture.node("u"), "alice").unwrap();
        fixture.forms.script_set_value(fixture.node("p"), "correct secret").unwrap();
        assert!(fixture.capture(false).is_none());
        let candidate = fixture.capture(true).unwrap();
        assert_eq!(candidate.origin, "https://login.example.test");
        assert_eq!(candidate.username, "alice");
        assert_eq!(candidate.password(), "correct secret");
        let plain = LOGIN.replace("method=post", "method=post enctype=text/plain");
        let mut fixture = Fixture::new(&plain);
        fixture.forms.script_set_value(fixture.node("u"), "alice").unwrap();
        fixture.forms.script_set_value(fixture.node("p"), "secret").unwrap();
        assert!(fixture.capture(true).is_none());
        for source in [LOGIN.replace("method=post", "method=get"),
            LOGIN.replace("action=/login", "action=https://other.example.test/login"),
            LOGIN.replace("action=/login", "action=http://login.example.test/login")] {
            let mut fixture = Fixture::new(&source);
            fixture.forms.script_set_value(fixture.node("p"), "secret").unwrap();
            assert!(fixture.capture(true).is_none());
            assert!(fixture.fill("https://login.example.test", "alice").is_err());
        }
    }

    #[test]
    fn capture_requires_unique_matching_fields_in_the_transmitted_post() {
        let mut fixture = Fixture::new(LOGIN);
        let (name, password, owner) = (fixture.node("u"), fixture.node("p"), fixture.node("f"));
        fixture.forms.script_set_value(name, "a+b@example.test").unwrap();
        fixture.forms.script_set_value(password, "p&=é word").unwrap();
        assert!(fixture.capture(true).is_some());
        for body in [
            b"user=a%2Bb%40example.test&pass=replaced".as_slice(),
            b"user=a%2Bb%40example.test",
            b"user=a%2Bb%40example.test&pass=p%26%3D%C3%A9+word&pass=other",
            b"user=someone&pass=p%26%3D%C3%A9+word",
        ] {
            let mut submission = fixture.forms.submit_request(
                &fixture.doc, owner, None, &fixture.current, &fixture.base,
            ).unwrap();
            let crate::http::Request::FormPost { body: sent, .. } = &mut submission.request else {
                panic!("expected fixture POST");
            };
            *sent = body.to_vec();
            assert!(capture(
                &fixture.doc, &fixture.forms, &fixture.visible, &fixture.current, &fixture.base,
                owner, None, &submission, true,
            ).is_none());
        }
    }

    #[test]
    fn a_sandbox_that_takes_the_origin_gets_no_saved_password_and_offers_none() {
        for (policy, allowed) in [("sandbox", false), ("sandbox allow-forms allow-scripts", false),
            ("sandbox allow-forms allow-same-origin", true), ("script-src 'self'", true)] {
            let mut fixture = Fixture::new(LOGIN);
            fixture.doc.style_policy = crate::csp::PolicySet::new(&fixture.current);
            fixture.doc.style_policy.add_header(policy);
            assert_eq!(fixture.fill("https://login.example.test", "alice").is_ok(), allowed, "{policy}");
            fixture.forms.script_set_value(fixture.node("p"), "secret").unwrap();
            assert_eq!(fixture.capture(true).is_some(), allowed, "{policy}");
        }
        // Every policy has to leave the origin.
        let mut fixture = Fixture::new(LOGIN);
        fixture.doc.style_policy = crate::csp::PolicySet::new(&fixture.current);
        fixture.doc.style_policy.add_header("sandbox allow-forms allow-same-origin");
        fixture.doc.style_policy.add_header("sandbox allow-forms");
        assert_eq!(fixture.fill("https://login.example.test", "alice").err().as_deref(),
            Some("The sandbox of this page keeps saved passwords away from it."));
    }

    #[test]
    fn insecure_pages_and_cross_origin_base_never_fill_or_capture() {
        let mut fixture = Fixture::new(LOGIN);
        fixture.current = navigation::address("http://localhost/start", &Location::home()).unwrap();
        fixture.base = fixture.current.clone();
        assert!(fixture.fill("http://localhost", "alice").is_err());
        fixture.forms.script_set_value(fixture.node("p"), "secret").unwrap();
        assert!(fixture.capture(true).is_none());
        let mut fixture = Fixture::new(LOGIN);
        fixture.base = navigation::address("https://other.example.test/", &Location::home()).unwrap();
        assert!(fixture.fill("https://login.example.test", "alice").is_err());
        fixture.forms.script_set_value(fixture.node("p"), "secret").unwrap();
        assert!(fixture.capture(true).is_none());
    }

    #[test]
    fn origin_and_ambiguous_or_new_password_fields_are_rejected() {
        let fixture = Fixture::new(LOGIN);
        for origin in ["https://example.test", "https://sub.login.example.test", "https://login.example.test:444"] {
            assert!(fixture.fill(origin, "alice").is_err());
        }
        for source in [LOGIN.replace("autocomplete=current-password", "autocomplete=new-password"),
            LOGIN.replace("autocomplete=username", "autocomplete=off"),
            LOGIN.replace("<form id=f", "<form autocomplete=off id=f"),
            LOGIN.replace("<input id=p", "<input name=other><input id=p"),
            LOGIN.replace("<button", "<input type=password name=confirmation><button"),
            LOGIN.replace("<input id=u", "<input type=url id=u")] {
            let mut fixture = Fixture::new(&source);
            assert!(fixture.fill("https://login.example.test", "alice").is_err());
            fixture.forms.script_set_value(fixture.node("p"), "secret").unwrap();
            assert!(fixture.capture(true).is_none());
        }
    }

    #[test]
    fn unrelated_forms_and_hidden_or_detached_fields_are_not_matched() {
        let source = "<form><input name=unrelated value=mallory></form><form id=f method=post><input id=p type=password name=pass></form>";
        let mut fixture = Fixture::new(source);
        assert!(fixture.fill("https://login.example.test", "alice").is_err());
        let target = fixture.fill("https://login.example.test", "").unwrap();
        assert!(target.form.username_node.is_none());
        fixture.forms.script_set_value(fixture.node("p"), "secret").unwrap();
        assert_eq!(fixture.capture(true).unwrap().username, "");
        for source in [LOGIN.replace("<input id=p", "<input hidden id=p"),
            LOGIN.replace("<form id=f", "<form inert id=f")] {
            let fixture = Fixture::new(&source);
            assert!(fixture.fill("https://login.example.test", "alice").is_err());
        }
        let mut fixture = Fixture::new(LOGIN);
        fixture.visible.clear();
        assert!(fixture.fill("https://login.example.test", "alice").is_err());
        let mut fixture = Fixture::new(LOGIN);
        let owner = fixture.node("f");
        for node in &mut fixture.doc.nodes {
            node.children.retain(|child| *child != owner);
        }
        // Stale control/layout records do not reconnect a detached form.
        assert!(fixture.fill("https://login.example.test", "alice").is_err());
    }

    #[test]
    fn changed_values_and_handler_reentrancy_invalidate_fill() {
        let mut fixture = Fixture::new(LOGIN);
        let target = fixture.fill("https://login.example.test", "alice").unwrap();
        let validate = |fixture: &Fixture, expected| target.validate(&fixture.doc, &fixture.forms,
            &fixture.visible, &fixture.current, &fixture.base, expected);
        assert!(validate(&fixture, None).is_ok());
        fixture.forms.script_set_value(fixture.node("u"), "alice").unwrap();
        assert!(validate(&fixture, None).is_err());
        assert!(validate(&fixture, Some("alice")).is_ok());
        fixture.forms.script_set_value(fixture.node("p"), "typed by user or handler").unwrap();
        assert!(validate(&fixture, Some("alice")).is_err());
        assert!(fixture.fill("https://login.example.test", "alice").is_err());
    }

    #[test]
    fn changed_destination_and_submitter_overrides_prevent_fill() {
        let mut fixture = Fixture::new(LOGIN);
        let target = fixture.fill("https://login.example.test", "alice").unwrap();
        fixture.base = navigation::address("https://other.example.test/", &Location::home()).unwrap();
        assert!(target.validate(&fixture.doc, &fixture.forms, &fixture.visible,
            &fixture.current, &fixture.base, None).is_err());
        for source in [LOGIN.replace("<button id=b", "<button formaction=https://other.example.test/ id=b"),
            LOGIN.replace("<button id=b", "<button formmethod=get id=b")] {
            assert!(Fixture::new(&source).fill("https://login.example.test", "alice").is_err());
        }
    }
}
