//! Native text-state sanitization and constraint syntax, independent of fetch policy.
//! HTML input URL/Email states and WHATWG URL writing grammar define these rules.
use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum TextInputState {
    #[default]
    Plain,
    Url,
    Email { multiple: bool },
}
impl TextInputState {
    pub(crate) fn from_type(kind: Option<&str>, multiple: bool) -> Self {
        match kind {
            Some(kind) if kind.eq_ignore_ascii_case("email") => Self::Email { multiple },
            Some(kind) if kind.eq_ignore_ascii_case("url") => Self::Url,
            _ => Self::Plain,
        }
    }
    pub(super) fn from_document(doc: &Document, node: usize) -> Self {
        if tag(doc, node) != "input" { return Self::Plain; }
        Self::from_type(doc.attr(node, "type"), doc.attr(node, "multiple").is_some())
    }
    fn for_each_sanitized(self, text: &str, mut emit: impl FnMut(char)) {
        if self == (Self::Email { multiple: true }) {
            for (index, part) in text.split(',').enumerate() {
                if index != 0 { emit(','); }
                for ch in part.trim_matches(ascii_whitespace).chars() { emit(ch); }
            }
        } else {
            // CR/LF are ASCII whitespace: trimming borrowed boundaries
            // before filtering them preserves the single-state algorithm.
            let text = if self == Self::Plain { text } else { text.trim_matches(ascii_whitespace) };
            for ch in text.chars().filter(|ch| !matches!(ch, '\r' | '\n')) { emit(ch); }
        }
    }
    pub(crate) fn sanitized_lengths(self, text: &str) -> (usize, usize) {
        let (mut units, mut bytes) = (0usize, 0usize);
        self.for_each_sanitized(text, |ch| { units += ch.len_utf16(); bytes += ch.len_utf8(); });
        (units, bytes)
    }
    pub(crate) fn sanitized_equals(self, text: &str, chars: &[char]) -> bool {
        let (mut at, mut equal) = (0usize, true);
        self.for_each_sanitized(text, |ch| { equal &= chars.get(at) == Some(&ch); at += 1; });
        equal && at == chars.len()
    }
    pub(crate) fn editor(self, text: &str) -> Result<Editor, String> {
        let mut editor = Editor::default();
        let mut count = 0usize;
        self.for_each_sanitized(text, |_| count += 1);
        if count == 0 { return Ok(editor); }
        editor.chars.try_reserve_exact(count)
            .map_err(|_| "Could not reserve native input value.")?;
        self.for_each_sanitized(text, |ch| editor.chars.push(ch));
        editor.cursor = editor.chars.len();
        editor.anchor = editor.cursor;
        Ok(editor)
    }
    /// Compaction only removes characters. Existing user caret/selection indexes
    /// move with the retained text, without allocating or changing dirty flags.
    pub(crate) fn sanitize(self, editor: &mut Editor) {
        if !matches!(self, Self::Email { multiple: true }) {
            retain_editor(editor, |_, ch| !matches!(ch, '\r' | '\n'));
        }
        if self == Self::Plain { return; }
        if self == (Self::Email { multiple: true }) {
            let length = editor.chars.len();
            let (cursor, anchor) = (editor.cursor, editor.anchor);
            let (mut write, mut next_cursor, mut next_anchor, mut start) = (0, 0, 0, 0);
            while start <= length {
                let end = (start..length).find(|&at| editor.chars[at] == ',').unwrap_or(length);
                let mut left = start;
                let mut right = end;
                while left < right && ascii_whitespace(editor.chars[left]) { left += 1; }
                while right > left && ascii_whitespace(editor.chars[right - 1]) { right -= 1; }
                for read in left..right {
                    if read < cursor { next_cursor += 1; }
                    if read < anchor { next_anchor += 1; }
                    editor.chars[write] = editor.chars[read]; write += 1;
                }
                if end == length { break; }
                if end < cursor { next_cursor += 1; }
                if end < anchor { next_anchor += 1; }
                editor.chars[write] = ','; write += 1;
                start = end + 1;
            }
            editor.chars.truncate(write);
            editor.cursor = next_cursor; editor.anchor = next_anchor;
        } else {
            let left = editor.chars.iter().position(|&ch| !ascii_whitespace(ch)).unwrap_or(editor.chars.len());
            let right = editor.chars.iter().rposition(|&ch| !ascii_whitespace(ch)).map_or(left, |at| at + 1);
            retain_editor(editor, |at, _| at >= left && at < right);
        }
        editor.offset = editor.offset.min(editor.chars.len());
    }
}
fn ascii_whitespace(ch: char) -> bool { matches!(ch, '\t' | '\n' | '\x0c' | '\r' | ' ') }
fn retain_editor(editor: &mut Editor, mut keep: impl FnMut(usize, char) -> bool) {
    let (cursor, anchor) = (editor.cursor, editor.anchor);
    let (mut write, mut next_cursor, mut next_anchor) = (0, 0, 0);
    for read in 0..editor.chars.len() {
        let ch = editor.chars[read];
        if keep(read, ch) {
            if read < cursor { next_cursor += 1; }
            if read < anchor { next_anchor += 1; }
            editor.chars[write] = ch; write += 1;
        }
    }
    editor.chars.truncate(write);
    editor.cursor = next_cursor; editor.anchor = next_anchor;
    editor.offset = editor.offset.min(write);
}

pub(crate) fn email_address(chars: &[char]) -> bool {
    let Some(at) = chars.iter().position(|&ch| ch == '@') else { return false; };
    if at == 0 || !chars[..at].iter().all(|&ch| ch.is_ascii_alphanumeric()
        || matches!(ch, '.'|'!'|'#'|'$'|'%'|'&'|'\''|'*'|'+'|'/'|'='|'?'|'^'|'_'|'`'|'{'|'|'|'}'|'~'|'-')) { return false; }
    chars[at + 1..].split(|&ch| ch == '.').all(|label| !label.is_empty() && label.len() <= 63
        && label[0].is_ascii_alphanumeric() && label[label.len() - 1].is_ascii_alphanumeric()
        && label.iter().all(|ch| ch.is_ascii_alphanumeric() || *ch == '-'))
}

fn spend(work: &mut usize, count: usize) -> Result<(), String> {
    if count > *work { *work = 0; return Err("Input type-validation work allowance exhausted.".into()); }
    *work -= count; Ok(())
}
impl Forms {
    pub(crate) fn type_mismatch(&self, node: usize, work: &mut usize) -> Result<bool, String> {
        let Some(c) = self.controls.get(&node).filter(|c| c.kind == Kind::Text) else { return Ok(false); };
        if c.value.chars.is_empty() || c.text_state == TextInputState::Plain { return Ok(false); }
        spend(work, c.value.chars.len().checked_mul(4).ok_or("Input validation work overflow.")?)?;
        match c.text_state {
            TextInputState::Plain => Ok(false),
            TextInputState::Email { multiple: false } => Ok(!email_address(&c.value.chars)),
            TextInputState::Email { multiple: true } => Ok(c.value.chars.split(|&ch| ch == ',').any(|part| !email_address(part))),
            TextInputState::Url => absolute_url(&c.value.chars).map(|valid| !valid),
        }
    }
}

/// URL-field validation is syntax, not permission to fetch or open a URL.
/// IDNA domain validation remains an explicit unavailable dependency; it must
/// not be silently reported as an invalid URL or allowed without validation.
fn absolute_url(chars: &[char]) -> Result<bool, String> {
    let Some(colon) = chars.iter().position(|&ch| ch == ':') else { return Ok(false); };
    if colon == 0 || !chars[0].is_ascii_alphabetic()
        || !chars[1..colon].iter().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+'|'-'|'.')) { return Ok(false); }
    let scheme_is = |name: &str| chars[..colon].iter().copied().eq(name.chars())
        || chars[..colon].iter().map(char::to_ascii_lowercase).eq(name.chars());
    let file = scheme_is("file");
    let special = file || ["http", "https", "ftp", "ws", "wss"].iter().any(|name| scheme_is(name));
    let rest = &chars[colon + 1..];
    let fragment = rest.iter().position(|&ch| ch == '#').unwrap_or(rest.len());
    if fragment < rest.len() && !url_units(&rest[fragment + 1..]) { return Ok(false); }
    let rest = &rest[..fragment];
    let query = rest.iter().position(|&ch| ch == '?').unwrap_or(rest.len());
    if query < rest.len() && !url_units(&rest[query + 1..]) { return Ok(false); }
    let path = &rest[..query];
    if path.starts_with(&['/', '/']) {
        let end = path[2..].iter().position(|&ch| ch == '/').map_or(path.len(), |at| at + 2);
        if !url_units(&path[end..]) { return Ok(false); }
        authority(&path[2..end], special, file)
    } else if special {
        Ok(false)
    } else {
        Ok(url_units(path))
    }
}
fn url_units(chars: &[char]) -> bool {
    let mut at = 0;
    while at < chars.len() {
        let ch = chars[at];
        if ch == '%' {
            if at + 2 >= chars.len() || !chars[at + 1].is_ascii_hexdigit() || !chars[at + 2].is_ascii_hexdigit() { return false; }
            at += 3; continue;
        }
        let point = ch as u32;
        if !(ch.is_ascii_alphanumeric() || matches!(ch, '!'|'$'|'&'|'\''|'('|')'|'*'|'+'|','|'-'|'.'|'/'|':'|';'|'='|'?'|'@'|'_'|'~')
            || (0xa0..=0x10fffd).contains(&point) && !(0xfdd0..=0xfdef).contains(&point) && point & 0xffff < 0xfffe) { return false; }
        at += 1;
    }
    true
}
fn authority(chars: &[char], special: bool, file: bool) -> Result<bool, String> {
    if chars.is_empty() { return Ok(file || !special); }
    // The URL writing grammar excludes userinfo even though the URL parser
    // can recover credentials. No network credential policy is consulted here.
    if chars.contains(&'@') { return Ok(false); }
    if chars[0] == '[' {
        let Some(close) = chars.iter().position(|&ch| ch == ']') else { return Ok(false); };
        let mut bytes = [0u8; 45];
        if close == 0 || close - 1 > bytes.len() { return Ok(false); }
        for (at, &ch) in chars[1..close].iter().enumerate() { if !ch.is_ascii() { return Ok(false); } bytes[at] = ch as u8; }
        let address = std::str::from_utf8(&bytes[..close - 1]).expect("Checked ASCII IPv6 spelling");
        if address.parse::<std::net::Ipv6Addr>().is_err() { return Ok(false); }
        // URL writing requires shortest individual hexadecimal/decimal pieces.
        // The parser also accepts leading zeroes; compression placement and
        // letter case remain valid independently of this per-piece rule.
        if address.split([':', '.']).any(|piece| piece.len() > 1 && piece.starts_with('0')) { return Ok(false); }
        return Ok(if close + 1 == chars.len() { true } else { !file && chars[close + 1] == ':' && port(&chars[close + 2..]) });
    }
    let colon = chars.iter().rposition(|&ch| ch == ':');
    if file && colon.is_some() { return Ok(false); }
    let end = colon.unwrap_or(chars.len());
    if colon.is_some() && (end == 0 || !port(&chars[end + 1..])) { return Ok(false); }
    let host = &chars[..end];
    if host.is_empty() { return Ok(false); }
    if !special {
        return Ok(url_units(host) && !host.iter().any(|ch| matches!(ch, '\0'|'\t'|'\n'|'\r'|' '|'#'|'/'|':'|'<'|'>'|'?'|'@'|'['|'\\'|']'|'^'|'|')));
    }
    domain(host)
}
fn port(chars: &[char]) -> bool {
    let mut value = 0u32;
    for &ch in chars {
        if !ch.is_ascii_digit() { return false; }
        value = value * 10 + (ch as u32 - '0' as u32);
        if value > 65535 { return false; }
    }
    true
}
fn domain(chars: &[char]) -> Result<bool, String> {
    if chars.iter().any(|ch| !ch.is_ascii()) || chars.split(|&ch| ch == '.').any(|label| label.len() >= 4
        && label[..4].iter().map(char::to_ascii_lowercase).eq("xn--".chars())) {
        return Err("URL input international-domain validation requires the IDNA implementation.".into());
    }
    let trailing_dot = chars.last() == Some(&'.');
    let chars = if trailing_dot { &chars[..chars.len() - 1] } else { chars };
    if chars.is_empty() || chars.len() > 253 { return Ok(false); }
    let last = chars.rsplit(|&ch| ch == '.').next().unwrap();
    let numeric = last.iter().all(char::is_ascii_digit) || last.len() >= 2
        && last[0] == '0' && matches!(last[1], 'x'|'X') && last[2..].iter().all(char::is_ascii_hexdigit);
    if numeric {
        if trailing_dot { return Ok(false); }
        let mut count = 0;
        for part in chars.split(|&ch| ch == '.') {
            count += 1;
            if part.is_empty() || part.len() > 3 || part.len() > 1 && part[0] == '0' || !part.iter().all(char::is_ascii_digit) { return Ok(false); }
            let value = part.iter().fold(0u16, |value, &ch| value * 10 + ch as u16 - '0' as u16);
            if value > 255 { return Ok(false); }
        }
        return Ok(count == 4);
    }
    Ok(chars.split(|&ch| ch == '.').all(|label| !label.is_empty() && label.len() <= 63
        && label[0].is_ascii_alphanumeric() && label[label.len() - 1].is_ascii_alphanumeric()
        && !(label.len() >= 4 && label[2] == '-' && label[3] == '-')
        && label.iter().all(|ch| ch.is_ascii_alphanumeric() || *ch == '-')))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn chars(s: &str) -> Vec<char> { s.chars().collect() }
    fn node(doc: &Document, id: &str) -> usize { (0..doc.nodes.len()).find(|&n| doc.attr(n,"id") == Some(id)).unwrap() }
    #[test]
    fn native_email_url_sanitizers_keep_distinct_single_multiple_and_caret_rules() {
        for (state, raw, expected) in [
            (TextInputState::Plain, " \ta\r\nb \t", " \tab \t"),
            (TextInputState::Url, " \thttps://ex\r\nample.test/\t ", "https://example.test/"),
            (TextInputState::Email { multiple: false }, " \r\na@ex\r\nample.test\t ", "a@example.test"),
            (TextInputState::Email { multiple: true }, " \ta@example.test ,\r\n b@example.test\t , ", "a@example.test,b@example.test,"),
            (TextInputState::Email { multiple: true }, " a@exam\nple.test ", "a@exam\nple.test"),
        ] { assert_eq!(state.editor(raw).unwrap().text(), expected); }
        let mut e = Editor::default(); e.chars=chars("  a@x , b@y  "); e.cursor=8; e.anchor=2; e.offset=5;
        TextInputState::Email { multiple: true }.sanitize(&mut e);
        assert_eq!(e.text(), "a@x,b@y"); assert_eq!((e.cursor,e.anchor,e.offset),(4,0,5));
        TextInputState::Email { multiple: true }.sanitize(&mut e);
        assert_eq!((e.text(),e.cursor,e.anchor),("a@x,b@y".into(),4,0));
    }
    #[test]
    fn native_email_url_empty_sanitized_values_retain_no_raw_editor_capacity() {
        let newlines = "\r\n".repeat(MAX_VALUE_UNITS);
        let whitespace = " \t\r\n".repeat(MAX_VALUE_UNITS);
        for (state, raw) in [
            (TextInputState::Plain, newlines.as_str()),
            (TextInputState::Url, whitespace.as_str()),
            (TextInputState::Email { multiple: false }, whitespace.as_str()),
            (TextInputState::Email { multiple: true }, whitespace.as_str()),
        ] {
            let editor = state.editor(raw).unwrap();
            assert!(editor.chars.is_empty());
            assert_eq!(editor.chars.capacity(), 0, "Sanitized empty input must not retain discarded raw storage");
            assert_eq!((editor.cursor,editor.anchor,editor.offset),(0,0,0));
        }
        let padded = format!("{whitespace}a@example.test{whitespace},{whitespace}b@example.test{whitespace}");
        let editor = TextInputState::Email { multiple: true }.editor(&padded).unwrap();
        assert_eq!(editor.text(), "a@example.test,b@example.test");
        assert!(editor.chars.capacity() < MAX_VALUE_UNITS, "Token whitespace must not inflate retained editor storage");
    }
    #[test]
    fn native_email_url_live_preflight_preserves_bounds_and_same_editor() {
        let doc=crate::html::parse("<input id=e type=email multiple value='a@example.test,b@example.test'>");
        let mut forms=Forms::new(&doc);let e=node(&doc,"e");
        {let editor=&mut forms.controls.get_mut(&e).unwrap().value;editor.cursor=5;editor.anchor=2;editor.offset=1;}
        let plan=forms.prepare_text_live(e," a@example.test , b@example.test ").unwrap();
        assert!(matches!(&plan,InputPlan::Live { value: None, .. }));
        plan.commit(&mut forms);
        let editor=&forms.controls[&e].value;
        assert_eq!((editor.text(),editor.cursor,editor.anchor,editor.offset),("a@example.test,b@example.test".into(),5,2,1));
        assert!(forms.controls[&e].dirty_value);
        let over="x".repeat(MAX_VALUE_UNITS+1);
        let error=match forms.prepare_text_live(e,&over){Err(error)=>error,Ok(_)=>panic!("Oversize value must be refused")};
        assert_eq!(error,"A form value is limited to 4096 UTF-16 units.");
        assert_eq!(forms.script_set_value(e,&over).unwrap_err(),"A form value is limited to 4096 UTF-16 units.");
        forms.limited=true;
        let error=match forms.prepare_text_live(e,"one@example.test"){Err(error)=>error,Ok(_)=>panic!("Aggregate refusal must be preserved")};
        assert_eq!(error,"Native form limits already exceeded; no text INPUT was changed.");
        assert_eq!(forms.controls[&e].value.text(),"a@example.test,b@example.test");
    }
    #[test]
    fn native_email_url_admission_counts_actual_multiple_email_units() {
        let doc=crate::html::parse("<input id=multiple type=email multiple><input id=single type=email>");
        let multiple=node(&doc,"multiple");let single=node(&doc,"single");
        let at_limit=format!("a{}b","\r\n".repeat((MAX_VALUE_UNITS-2)/2));
        let (control,_)=super::super::text_inputs::text_control(&doc,multiple,"","",Some(&at_limit)).unwrap();
        assert_eq!(control.value.chars.iter().map(|ch|ch.len_utf16()).sum::<usize>(),MAX_VALUE_UNITS);
        assert_eq!(control.value.text(),at_limit);
        let over=format!("{at_limit}c");
        assert!(super::super::text_inputs::text_control(&doc,multiple,"","",Some(&over)).is_err());
        let (single,_)=super::super::text_inputs::text_control(&doc,single,"","",Some(&over)).unwrap();
        assert_eq!(single.value.text(),"abc");
    }
    #[test]
    fn native_email_abnf_accepts_html_addresses_and_rejects_mailbox_syntax() {
        for s in ["a@b", ".a..@3-x.test", "a+b/c!?@EXAMPLE.test", "first.last@example.test", "x@xn--bcher-kva.test"] { assert!(email_address(&chars(s)),"{s}"); }
        for s in ["", "@b", "a@", "a@-b.test", "a@b-.test", "a@b..test", "a@b.", "a@@b", "a b@x", "\"a\"@x", "a@b_c", "a@é.test", "a\n@b", "a@b,c@d"] { assert!(!email_address(&chars(s)),"{s}"); }
        assert!(email_address(&chars(&format!("a@{}.test","a".repeat(63)))));
        assert!(!email_address(&chars(&format!("a@{}.test","a".repeat(64)))));
    }
    #[test]
    fn native_url_input_grammar_does_not_borrow_network_permissions() {
        for s in ["https://example.test", "HTTP://example.test:0/a%00b?q=é#end", "ftp://192.0.2.1:65535/a", "wss://[2001:db8::1]/", "https://[2001:DB8::1]/", "https://[0:0:0:0:0:0:0:1]/", "https://[2001:0:0:1::1:1]/", "https://[::ffff:192.0.2.1]/", "file:///C:/hello%20world", "file://localhost/path", "mailto:a@example.test", "urn:isbn:1234", "about:blank", "data:text/plain,hello", "custom:", "custom:/path", "custom:///path", "custom://opaque_host:27/path"] { assert_eq!(absolute_url(&chars(s)),Ok(true),"{s}"); }
        for s in ["/relative", "example.test", "1bad:x", "http:example.test", "https:///missing", "https://a:65536/", "https://a:-1/", "https://[broken]/", "https://[2001:0db8::1]/", "https://[::0001]/", "https://[0:00::1]/", "https://[::ffff:192.000.2.1]/", "https://user:secret@example.test/", "https://a/a b", "https://a/%z0", "https://a/#two#hash", "https://a_b/", "https://127.1/", "https://0127.0.0.1/", "https://256.0.0.1/", "https://127.0.0.1./", "file://host:80/path"] { assert_eq!(absolute_url(&chars(s)),Ok(false),"{s}"); }
        for s in ["https://é.test/", "https://xn--bcher-kva.test/"] { assert!(absolute_url(&chars(s)).unwrap_err().contains("IDNA")); }
    }
    #[test]
    fn native_email_url_controls_edit_validate_reset_and_serialize_actual_values() {
        let doc=crate::html::parse("<form id=f action='/save' method=post><input id=e name=email type=email multiple value=' first@example.test , second@example.test '><input id=u name=url type=url value=' https://example.test/a '><button id=b>Save</button></form>");
        let mut forms=Forms::new(&doc);let(e,u,f,b)=(node(&doc,"e"),node(&doc,"u"),node(&doc,"f"),node(&doc,"b"));
        assert!(forms.controls[&e].editable()&&forms.controls[&u].focusable());
        assert_eq!(forms.controls[&e].value.text(),"first@example.test,second@example.test");
        assert_eq!(forms.controls[&u].value.text(),"https://example.test/a");
        forms.script_set_value(e,"invalid").unwrap();assert!(forms.validate_submission(&doc,f,Some(b)).unwrap_err().contains("email address"));
        forms.controls.get_mut(&e).unwrap().value.select_all();forms.controls.get_mut(&e).unwrap().insert(" a@example.test , b@example.test ");
        forms.script_set_value(u,"mailto:hello@example.test").unwrap();
        let location=crate::navigation::address("https://form.test/start",&Location::home()).unwrap();
        let submission=forms.submit_request(&doc,f,Some(b),&location,&location).unwrap();
        let crate::http::Request::FormPost{body,..}=submission.request else{panic!("POST")};
        assert_eq!(body,b"email=a%40example.test%2Cb%40example.test&url=mailto%3Ahello%40example.test");
        ResetPlan::prepare(&forms,&doc,f,usize::MAX).unwrap().commit(&mut forms);
        assert_eq!(forms.controls[&e].value.text(),"first@example.test,second@example.test");
        assert!(!forms.controls[&e].dirty_value&&!forms.controls[&e].last_value_change_user);
    }
    #[test]
    fn native_email_multiple_checks_each_pattern_and_refuses_work_exhaustion() {
        let doc=crate::html::parse("<input id=e type=email multiple pattern='.+@example[.]test' value='a@example.test,b@example.test'>");let mut forms=Forms::new(&doc);let e=node(&doc,"e");
        let mut work=usize::MAX;let mut copies=usize::MAX;
        assert!(!forms.pattern_mismatch(&doc,e,&mut work,&mut copies,usize::MAX).unwrap());
        forms.script_set_value(e,"a@example.test,b@other.test").unwrap();assert!(forms.pattern_mismatch(&doc,e,&mut work,&mut copies,usize::MAX).unwrap());
        assert!(!forms.type_mismatch(e,&mut work).unwrap());
        let before=forms.controls[&e].value.text();work=0;assert!(forms.type_mismatch(e,&mut work).is_err());assert_eq!(forms.controls[&e].value.text(),before);
        forms.script_set_value(e,"").unwrap();assert!(!forms.type_mismatch(e,&mut work).unwrap());
        forms.script_set_value(e,",").unwrap();work=100;assert!(forms.type_mismatch(e,&mut work).unwrap());
    }
}
