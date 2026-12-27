//! HTMLFormElement.submit() snapshots supported form data before yielding to
//! App's existing navigation queue. No script-controlled request starts here.
//! requestSubmit shares this serializer and queue after synchronous validation
//! and trusted submit-event delivery in the current caller job.
use super::*;
use crate::navigation::Location;

impl Bridge<'_> {
    pub(super) fn form_receiver(&self, object: u32) -> bool {
        node_index(object)
            .is_some_and(|node| node < self.doc.nodes.len() && tag(self.doc, node) == "form")
    }

    pub(super) fn form_submit_method(&self, object: u32) -> Option<&'static str> {
        if !self.form_receiver(object) { return None; }
        // Native form named properties override prototype methods. A field
        // named or identified as "submit" must remain that actual field.
        if self.form_named_control(object,"submit") {
            None
        } else {
            Some("submit")
        }
    }

    pub(super) fn form_named_control(&self, object:u32, name:&str) -> bool {
        let Some(form) = node_index(object).filter(|_|self.form_receiver(object)) else {return false;};
        self.forms.controls.iter().any(|(&node, control)| {
            control.owner == Some(form)
                && control.kind != Kind::Image
                && (self.doc.dom_attr(node,"id").is_some_and(|value|value==name)
                    || self.doc.dom_attr(node,"name").is_some_and(|value|value==name))
        })
    }

    pub(super) fn submit_form(&mut self, object: u32) -> Result<Value, String> {
        let form = self.node(object)?;
        if tag(self.doc, form) != "form" {
            return Err("submit() requires a form receiver.".into());
        }
        self.queue_form_submission(form)
    }

    pub(super) fn native_script_form_submission_available(&mut self, form: u32) -> Result<bool, String> {
        self.native_node_access(form).map_err(|(_, error)| error)?;
        let owner = self.node(form)?;
        if self.state.retiring || self.state.beforeunload_dispatching {
            return Ok(false);
        }
        self.state.rebuild(self.doc)?;
        if !self.doc.nodes.connected(owner) || self.form_entry_list_active(form)? {
            return Ok(false);
        }
        if self.state.navigation_requests >= 16 {
            return Err("Script navigation request limit reached (16 per document).".into());
        }
        self.script_form_location()?;
        Ok(true)
    }

    fn script_form_location(&self) -> Result<&Location, String> {
        let current = &self.state.location.as_ref()
            .ok_or("Script form submission requires a committed document URL.")?.source;
        if current.url.is_none() {
            return Err("Script form submission requires an HTTP or HTTPS document.".into());
        }
        Ok(current)
    }

    pub(super) fn native_script_form_submission_target(
        &mut self, form: u32, submitter: Option<u32>,
    ) -> Result<Option<(crate::forms::SubmissionTarget, Location)>, String> {
        if !self.native_script_form_submission_available(form)? {
            return Ok(None);
        }
        let owner = self.node(form)?;
        let submitter = submitter.map(|button| self.node(button)).transpose()?;
        let current = self.script_form_location()?.clone();
        let base = self.state.dynamic.base.as_ref().unwrap_or(&current);
        let target = self.forms.submission_target_with_policy(self.doc, owner, submitter, &current, base,
            true, Some(&self.state.dynamic.policy))?;
        self.state.copies(64 * 1024)?;
        Ok(Some((target, current)))
    }

    fn queue_form_submission(&mut self, form: usize) -> Result<Value, String> {
        if !self.native_script_form_submission_available(node_handle(form))? {
            return Ok(Value::Undefined);
        }
        let current = self.script_form_location()?.clone();
        self.state.work(self.forms.controls.len())?;
        let copy_work = self.forms.controls.values().fold(0usize, |total, control| {
            total.saturating_add(control.name.len()).saturating_add(control.value.chars.len().saturating_mul(4))
        });
        self.state.copies(copy_work.saturating_mul(3).saturating_add(64 * 1024))?;
        let base = self.state.dynamic.base.as_ref().unwrap_or(&current);
        let submission = self.forms.script_submit_request_with_policy(self.doc, form, &current, base,
            &self.state.dynamic.policy)?;
        self.queue_form_navigation(submission, &current)?;
        Ok(Value::Undefined)
    }

    pub(super) fn queue_form_navigation(
        &mut self, submission: crate::forms::Submission, current: &Location,
    ) -> Result<(), String> {
        let origin = current.url.as_ref().ok_or("Script form submission requires an HTTP or HTTPS document.")?;
        if submission
            .location
            .url
            .as_ref()
            .is_none_or(|target| !target.same_origin(origin))
        {
            return Err("Script form submission must keep the document's scheme, host and port in this build.".into());
        }
        self.state
            .dynamic
            .policy
            .allows_form_action(&submission.location)?;
        if self.state.execution_interrupt.as_ref().is_some_and(|stop| stop.is_cancelled()) {
            return Err("Script execution cancelled.".into());
        }
        script_text_content::deadline(self.state)?;
        self.state.navigation_requests += 1;
        self.state.navigation = Some(Navigation {
            target: submission.location,
            request: submission.request,
            form_policy: Some(self.state.dynamic.policy.clone()),
            replace: false,
            reload: false,
            fragment_navigation: false,
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(html:&str,source:&str,policy:&str)->Page{run_with_page(html,source,policy,Page::for_test())}
    fn run_with_page(html: &str, source: &str, policy: &str, page: Page) -> Page {
        run_fixture(html, source, policy, page).2
    }
    fn run_fixture(html: &str, source: &str, policy: &str, mut page: Page) -> (Document, Forms, Page) {
        let mut doc = crate::html::parse(html);
        doc.scripting_enabled = true;
        let mut forms = Forms::new(&doc);
        let location = crate::navigation::address(
            "https://example.test/home",
            &crate::navigation::Location::home(),
        )
        .unwrap();
        page.set_location(&location);
        page.set_resource_base(&location);
        let mut policies = crate::csp::PolicySet::new(&location);
        if !policy.is_empty() {
            policies.add_header(policy);
        }
        page.start_with_policy(
            &mut doc,
            &mut forms,
            &[Script {
                node: usize::MAX,
                source: source.into(),
                label: "form submit fixture".into(),
            }],
            &policies,
        );
        (doc, forms, page)
    }

    #[test]
    fn form_interface_real_prototype_submit_named_controls_and_saved_roots() {
        let page=run_with_page("<body><form name=f><input name=constructor value=constructor-field><input name=submit value=submit-field><input name=inheritedProbe value=probe-field><input name=getAttribute value=method-field><input name=children value=children-field></form><form name=other></form></body>",r#"
var f=document.f,other=document.other,C=HTMLFormElement,P=C.prototype;
if(!(f instanceof C)||!(f instanceof HTMLElement)||Object.getPrototypeOf(f)!==P||Object.getPrototypeOf(P)!==HTMLElement.prototype||Object.getPrototypeOf(C)!==HTMLElement||other.constructor!==C||Object.prototype.toString.call(f)!=='[object HTMLFormElement]')throw 'genuine form interface';
if(f.getAttribute.value!=='method-field'||typeof f.children.length!=='number'||Element.prototype.getAttribute.call(f,'name')!=='f'||String(other)!=='[object HTMLFormElement]')throw 'named native member precedence';
if(f.constructor.value!=='constructor-field')throw 'named constructor';if(f.submit.value!=='submit-field')throw 'named submit';if(other.submit!==P.submit)throw 'canonical prototype submit';
var calls=0;Object.defineProperty(P,'inheritedProbe',{get:function(){calls++;return this;},configurable:true});
if(f.inheritedProbe.value!=='probe-field'||calls!==0||other.inheritedProbe!==other||calls!==1)throw 'named control precedence over author prototype';
var method=Object.getOwnPropertyDescriptor(P,'submit');if(method.value.name!=='submit'||method.value.length!==0||!method.enumerable||!method.writable||!method.configurable)throw 'canonical submit descriptor';
for(var call of [function(){new C();},function(){C();},function(){method.value.call(document.body);}]){var caught=false;try{call();}catch(e){caught=e instanceof TypeError;}if(!caught)throw 'native form brand';}
P.submit=function(){return this;};if(other.submit()!==other||f.submit.value!=='submit-field')throw 'ordinary prototype override';delete P.submit;
if(typeof other.submit!=='undefined'||'submit' in other||f.submit.value!=='submit-field')throw 'deleted prototype operation resurrected';Object.defineProperty(P,'submit',method);
var inert=document.implementation.createHTMLDocument('inert').createElement('form');if(!(inert instanceof C))throw 'real inert class';
try{method.value.call(inert);throw 'inert fake submission';}catch(e){if(!(e instanceof DOMException)||e.name!=='NotSupportedError')throw e;}
var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);if(frame.contentWindow.HTMLFormElement===C||f instanceof frame.contentWindow.HTMLFormElement)throw 'owner interface identity';
delete window.HTMLFormElement;if(!(other instanceof C)||P.constructor!==C||f.constructor.value!=='constructor-field')throw 'saved canonical roots';
"#, "",Page::new());
        assert_eq!(page.error_count(),0,"{}",page.report());assert!(page.state.navigation.is_none());
    }

    #[test]
    fn form_submit_snapshots_values_bypasses_validation_and_omits_submitter() {
        let html = "<form id=f name=f action='/search'><input name=required required><textarea name=q>before</textarea><button name=go value=button>Search</button></form>";
        let mut page = run(html, "document.f.onsubmit=function(){throw Error('submit event must not run');};if(typeof document.f.submit!=='function' || !('submit' in document.f))throw Error('native method');if(document.f.getAttribute('action')!=='/search')throw Error('form attribute method');document.f.addEventListener('submit',function(){throw Error('unexpected listener');});document.f.submit();document.f.q.value='after';", "");
        assert_eq!(page.error_count(), 0, "{}", page.report());
        let navigation = page.take_navigation().unwrap();
        assert_eq!(
            navigation.target.display(),
            "https://example.test/search?required=&q=before"
        );
        assert!(!navigation.request.is_post());
        assert!(navigation.form_policy.is_some());
        assert!(!navigation.fragment_navigation);
    }

    #[test]
    fn form_submit_preserves_name_shadow_and_rejects_incompatible_receivers() {
        let mut page = run("<body><form name=f><input name=submit value=field></form><form name=other></form></body>", "if(document.f.submit.value!=='field')throw Error('name shadow lost');var caught=0;try{document.f.submit();}catch(e){if(e.name==='TypeError')caught++;}var fn=document.other.submit;try{fn.call(document.body);}catch(e){if(e.name==='TypeError')caught++;}try{fn();}catch(e){if(e.name==='TypeError')caught++;}if(caught!==3)throw Error('receiver validation '+caught);fn.call(document.f);", "");
        assert_eq!(page.error_count(), 0, "{}", page.report());
        assert_eq!(
            page.take_navigation().unwrap().target.display(),
            "https://example.test/home?submit=field"
        );
    }

    #[test]
    fn form_submit_policy_origin_and_navigation_limits_precede_queueing() {
        for (html, source, policy) in [
            ("<form name=f action='https://other.test/search'><input name=q value=private></form>", "document.f.submit();", ""),
            ("<form name=f action='http://example.test/search'></form>", "document.f.submit();", ""),
            ("<form name=f action='/search'></form>", "document.f.submit();", "form-action 'none'"),
            ("<form name=f action='/search'></form>", "for(var i=0;i<17;i++)document.f.submit();", ""),
        ] {
            let page = run(html, source, policy);
            assert_eq!(page.error_count(), 1, "{}", page.report());
            if !source.contains("17") { assert!(page.state.navigation.is_none()); }
        }
        let mut page = run(
            "<form name=f><input name=q value=first></form>",
            "document.f.submit();document.f.q.value='last';document.f.submit();",
            "default-src 'none'; script-src 'unsafe-inline'",
        );
        assert_eq!(page.error_count(), 0, "{}", page.report());
        assert_eq!(
            page.take_navigation().unwrap().target.display(),
            "https://example.test/home?q=last"
        );
    }

    #[test]
    fn local_form_submit_cannot_acquire_network_navigation() {
        let mut doc = crate::html::parse(
            "<form name=f action='https://example.test/search'><input name=q value=private></form>",
        );
        doc.scripting_enabled = true;
        let mut forms = Forms::new(&doc);
        let mut page = Page::for_test();
        page.set_location(&crate::navigation::Location::home());
        page.start(
            &mut doc,
            &mut forms,
            &[Script {
                node: 0,
                source: "document.f.submit();".into(),
                label: "local form submit".into(),
            }],
        );
        assert_eq!(page.error_count(), 1, "{}", page.report());
        assert!(page.report().contains("HTTP or HTTPS document"));
        assert!(page.take_navigation().is_none());
    }

    #[test]
    fn form_submission_entry_list_runs_after_submit_and_encodes_listener_edits() {
        let mut page = run(
            "<form name=f action='/original'><input name=q value=before><button name=go value=send>Send</button></form><form name=other></form>",
            r#"
var f = document.f, button = f.go, order = '', saved;
f.addEventListener('submit', function(e) {
    if (!e.isTrusted || e.submitter !== button) throw Error('submitter');
    order += 'submit;';
    f.q.value = 'from submit';
});
f.addEventListener('formdata', function(e) {
    order += 'formdata;';
    if (!e.isTrusted || !e.bubbles || e.cancelable ||
        !(e instanceof FormDataEvent) || e.target !== f) throw Error('formdata event');
    saved = e.formData;
    if (saved.get('q') !== 'from submit' || saved.get('go') !== 'send') throw Error('entry snapshot');
    f.submit();
    f.requestSubmit(button);
    var refused = false;
    try { new FormData(f); } catch (error) { refused = error.name === 'InvalidStateError'; }
    if (!refused || !(new FormData(document.other) instanceof FormData)) throw Error('entry guard');
    saved.set('q', 'after &');
    saved.append('upload', new File(['file contents'], 'a b.txt'));
    saved.append('line', 'x\ny');
    f.setAttribute('action', '/modified?discard');
});
f.requestSubmit(button);
if (order !== 'submit;formdata;') throw Error(order);
saved.set('q', 'too late');
"#,
            "",
        );
        assert_eq!(page.error_count(), 0, "{}", page.report());
        let navigation = page.take_navigation().unwrap();
        assert_eq!(
            navigation.target.display(),
            "https://example.test/modified?q=after+%26&go=send&upload=a+b.txt&line=x%0D%0Ay"
        );
        assert!(!navigation.request.is_post());
    }

    #[test]
    fn form_submission_entry_list_submit_bypasses_validation_and_reads_formdata_handler() {
        let mut page = run(
            "<form name=f action='/send'><input name=needed required><button name=go value=send>Send</button></form>",
            r#"
var f = document.f, count = 0;
f.onsubmit = function() { throw Error('unexpected submit event'); };
f.onformdata = function(e) {
    count++;
    if (!e.isTrusted || e.formData.has('go')) throw Error('wrong submit entry list');
    e.formData.set('needed', 'edited');
};
f.requestSubmit(f.go);
if (count !== 0) throw Error('invalid form submitted');
f.submit();
f.submit();
if (count !== 2) throw Error('entry guard was not cleared');
"#,
            "",
        );
        assert_eq!(page.error_count(), 0, "{}", page.report());
        assert_eq!(page.take_navigation().unwrap().target.display(), "https://example.test/send?needed=edited");
    }

    #[test]
    fn form_submission_entry_list_preserves_cancellation_and_final_policy() {
        let html = "<form name=f action='/safe'><button name=go>Send</button></form>";
        let mut page = run(html, r#"
var f = document.f;
f.onsubmit = function(e) { e.preventDefault(); };
f.onformdata = function() { throw Error('cancelled entry list'); };
f.requestSubmit(f.go);
"#, "");
        assert_eq!(page.error_count(), 0, "{}", page.report());
        assert!(page.take_navigation().is_none());

        for (action, policy, diagnostic) in [
            ("https://other.test/destination", "", "scheme, host and port"),
            ("http://example.test/destination", "", "unencrypted HTTP"),
            ("/blocked", "form-action https://example.test/safe", "form-action"),
        ] {
            let source = format!(
                "var f = document.f; f.onformdata = function() {{ f.setAttribute('action', '{action}'); }}; f.submit();"
            );
            let mut page = run(html, &source, policy);
            assert_eq!(page.error_count(), 1, "{}", page.report());
            assert!(page.report().contains(diagnostic), "{}", page.report());
            assert!(page.take_navigation().is_none());
        }
    }


    #[test]
    fn form_submission_entry_list_post_keeps_action_query_and_document_origin() {
        let mut page = run(
            "<form name=f method=post action='/original'><input name=q value=initial></form>",
            r#"
var f = document.f, saved;
f.onformdata = function(e) {
    saved = e.formData;
    saved.set('q', 'after &');
    saved.append('blob', new File(['not transferred'], 'c d.txt'));
    f.setAttribute('action', '/receive?token=keep');
};
f.submit();
saved.set('q', 'too late');
"#,
            "",
        );
        assert_eq!(page.error_count(), 0, "{}", page.report());
        let navigation = page.take_navigation().unwrap();
        assert_eq!(navigation.target.display(), "https://example.test/receive?token=keep");
        let crate::http::Request::FormPost { body, origin, .. } = navigation.request else {
            panic!("Expected an actual URL-encoded POST request");
        };
        assert_eq!(body, b"q=after+%26&blob=c+d.txt");
        assert_eq!(origin.unwrap().display(), "https://example.test/home");
    }

    #[test]
    fn plain_text_form_submission_uses_the_event_edited_list_for_both_methods() {
        use crate::http::{FormPostEncoding, Request};
        for method in ["submit", "requestSubmit"] {
            let mut page = run(
                "<form name=f method=post action='/receive?keep=yes'><input name=q value=seed></form>",
                &format!(r#"
var f = document.f, saved;
f.onformdata = function(e) {{
    saved = e.formData;
    saved.set('q', 'café + &');
    saved.append('q', 'two\rthree');
    f.enctype = 'text/plain';
}};
f.{method}();
saved.delete('q');
"#),
                "",
            );
            assert_eq!(page.error_count(), 0, "{}", page.report());
            let navigation = page.take_navigation().unwrap();
            assert_eq!(navigation.target.display(), "https://example.test/receive?keep=yes");
            let Request::FormPost { body, encoding, .. } = navigation.request else { panic!("POST") };
            assert_eq!(encoding, FormPostEncoding::PlainText);
            assert_eq!(body, "q=café + &\r\nq=two\r\nthree\r\n".as_bytes());
        }
    }

    #[test]
    fn multipart_form_submission_keeps_memory_file_bytes_for_both_methods() {
        use crate::http::{FormPostEncoding, Request};
        for method in ["submit", "requestSubmit"] {
            let mut page = run(
                "<form name=f method=post action='/receive?keep=yes'><input name=q value=seed></form>",
                &format!(r#"
var f = document.f, saved;
f.onformdata = function(e) {{
    saved = e.formData;
    saved.set('q', 'one\rtwo');
    saved.append('data', new File([new Uint8Array([255, 0, 1])], 'value.bin'));
    f.enctype = 'multipart/form-data';
}};
f.{method}();
saved.delete('q');
"#),
                "",
            );
            assert_eq!(page.error_count(), 0, "{}", page.report());
            let navigation = page.take_navigation().unwrap();
            assert_eq!(navigation.target.display(), "https://example.test/receive?keep=yes");
            let Request::FormPost {
                body, encoding: FormPostEncoding::Multipart(boundary), ..
            } = navigation.request else { panic!("multipart POST") };
            let boundary = boundary.as_str();
            let mut expected = format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"q\"\r\n\r\none\r\ntwo\r\n\
                 --{boundary}\r\nContent-Disposition: form-data; name=\"data\"; filename=\"value.bin\"\r\n\
                 Content-Type: application/octet-stream\r\n\r\n"
            ).into_bytes();
            expected.extend_from_slice(&[255, 0, 1]);
            expected.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
            assert_eq!(body, expected);
        }
    }

    #[test]
    fn form_submission_entry_list_recovers_after_encoded_size_refusal() {
        let _small = crate::forms::limits::small();
        let (mut doc, mut forms, mut page) = run_fixture(
            "<form name=f method=post action='/send'></form>",
            r#"
var f = document.f, saved;
f.onformdata = function(e) {
    saved = e.formData;
    saved.append('q', '&'.repeat(50000));
};
f.submit();
"#,
            "",
            Page::for_test(),
        );
        assert_eq!(page.error_count(), 1, "{}", page.report());
        assert!(page.report().contains("request limit"), "{}", page.report());
        assert!(page.take_navigation().is_none());
        assert!(page.state.synthetic_dispatches.is_empty());
        let recovery = page.console_eval(&mut doc, &mut forms, r#"
if (saved.get('q').length !== 50000) throw Error('observed payload was lost');
f.onformdata = null;
f.submit();
"#);
        assert_eq!(recovery.errors, 0, "{}", page.report());
        assert_eq!(page.state.navigation_requests, 1);
        let navigation = page.take_navigation().unwrap();
        let crate::http::Request::FormPost { body, .. } = navigation.request else {
            panic!("Expected an empty POST after recovery");
        };
        assert!(body.is_empty());
    }

}
