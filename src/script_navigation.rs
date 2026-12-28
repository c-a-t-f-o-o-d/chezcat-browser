//! Original, bounded Location requests and session-cookie DOM access.
//! URL resolution uses the browser's existing parser. The App executes a
//! navigation only after the current JavaScript job has returned.

use super::*;
use crate::navigation::Location;
use std::sync::Arc;

pub(super) const NAVIGATION_REQUEST_ALLOWANCE: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
enum LocationOperation {
    Assign,
    Replace,
    Reload,
    Hash,
    Search,
}

/// A page that no window gave cookies has a session of its own.
fn cookies_of<'a>(cookies: &'a mut Option<crate::cookies::Door>, url: &crate::url::HttpUrl) -> &'a crate::cookies::Door {
    cookies.get_or_insert_with(|| Arc::new(crate::cookies::Session::default()).door(crate::loader::numbered::Side::new(), Some(url)))
}

#[derive(Clone, Debug)]
pub struct Navigation {
    pub target: Location,
    pub request: crate::http::Request,
    pub form_policy: Option<crate::csp::PolicySet>,
    pub replace: bool,
    pub reload: bool,
    pub fragment_navigation: bool,
}

impl Page {
    pub(crate) fn set_cookies(&mut self, cookies: crate::cookies::Door) {
        self.state.cookies = Some(cookies);
    }

    #[cfg(test)]
    pub fn set_cookie_session(&mut self, cookies: Arc<crate::cookies::Session>) {
        let url = self.state.location.as_ref().and_then(|location| location.source.url.as_ref());
        self.state.cookies = Some(cookies.door(crate::loader::numbered::Side::new(), url));
    }

    /// Observe a queued author navigation without consuming its authority.
    pub fn has_navigation_request(&self) -> bool {
        self.state.navigation.is_some() || self.has_history_traversals()
    }

    pub fn take_navigation(&mut self) -> Option<Navigation> {
        self.state.navigation.take()
    }

    pub fn has_host_tasks(&self) -> bool {
        if self.state.retiring {
            return false;
        }
        self.has_media_promise_effects() || self.has_media_tasks() || self.has_media_selection() || self.has_navigation_request()
            || self.next_fetch_body_read().is_some()
            || self.state.history.pending
            || self.state.fragments.waits()
            || self.state.stopped
            || !self.state.dynamic.pending.is_empty()
            || !self.state.stylesheets.pending.is_empty()
            || !self.state.stylesheets.removed.is_empty()
            || self.state.images.has_changes()
            || self.state.focus_moved()
            // The parser can go on with what follows a script or a sheet.
            || self.state.dynamic.ordered_retry.is_some()
    }

    pub fn host_error(&mut self, label: &str, error: &str) {
        self.state.error(label, error);
    }
}

impl Bridge<'_> {
    pub(super) fn location_instance_owner(&self,object:u32)->Option<u32>{if object==LOCATION {self.state.location.is_some().then_some(WINDOW)}else{self.frame_location_owner(object)}}
    pub(super) fn location_string_setter(object: u32, property: &str) -> bool {
        matches!(object, WINDOW | DOCUMENT) && property == "location"
            || object == LOCATION && matches!(property, "href" | "hash" | "search")
    }

    fn queue_navigation(
        &mut self,
        reference: &str,
        operation: LocationOperation,
    ) -> Result<(), String> {
        if self.state.retiring || self.state.beforeunload_dispatching {
            return Ok(());
        }
        let current = &self
            .state
            .location
            .as_ref()
            .ok_or("Location requires a committed document URL.")?
            .source;
        let target = crate::navigation::resolve(reference, current)?;
        if operation == LocationOperation::Hash
            && current.fragment.as_deref().unwrap_or("") == target.fragment.as_deref().unwrap_or("")
        {
            return Ok(());
        }
        // HTML Location-object navigate: auto becomes replace only before
        // complete loading without transient incumbent-window activation.
        // Capture here, not when App later drains the completed JS job.
        let replace = matches!(operation, LocationOperation::Replace | LocationOperation::Reload)
            || (!self.state.document_complete
                && !self.state.incumbent_has_transient_activation(Instant::now()));
        if operation != LocationOperation::Reload && self.state.history.active.is_some()
            && script_fragment_moves::stays(current, &target)
        {
            let same = target == *current;
            return self.begin_fragment_move(target, replace || same);
        }
        let origin = current
            .url
            .as_ref()
            .ok_or("Script navigation currently requires an HTTP or HTTPS document.")?;
        let destination = target.url.as_ref().ok_or("Location requires a web destination.")?;
        // A child can hold a reference to the main Location. Only the main
        // window itself may request an origin change, and only for a full URL.
        if !origin.same_origin(destination) {
            if !matches!(operation, LocationOperation::Assign | LocationOperation::Replace)
                || self.state.navigation_incumbent != Some(WINDOW)
                || !crate::navigation::secure_location_target(origin.secure, destination)
            {
                return Err(
                    "Cross-origin Location navigation requires an eligible top-level HTTPS request."
                        .into(),
                );
            }
            if self.state.history.active.is_some() {
                self.validate_history_active().map_err(|(_, message)| message)?;
            }
            self.state.dynamic.policy.check_script_sandbox()?;
        }
        if self.state.navigation_requests >= NAVIGATION_REQUEST_ALLOWANCE {
            return Err("Script navigation request limit reached (16 per document).".into());
        }
        self.state.navigation_requests += 1;
        // Multiple requests in one job replace the outstanding request. The
        // executing realm is never destroyed underneath an active callback.
        self.state.navigation = Some(Navigation {
            target,
            request: crate::http::Request::Get,
            form_policy: None,
            replace,
            reload: operation == LocationOperation::Reload,
            fragment_navigation: reference.contains('#'),
        });
        Ok(())
    }

    pub(super) fn set_location_value(
        &mut self,
        object: u32,
        property: &str,
        value: &Value,
    ) -> Result<(), String> {
        let text = self.text(value)?;
        let (reference, operation) = if object == LOCATION && property == "hash" {
            (format!("#{}", text.strip_prefix('#').unwrap_or(&text)), LocationOperation::Hash)
        } else if object == LOCATION && property == "search" {
            let location = self
                .state
                .location
                .as_ref()
                .ok_or("Location is unavailable.")?;
            let query = text.strip_prefix('?').unwrap_or(&text);
            // A pathname beginning with "//" must not become an authority
            // when the URL is resolved again after a query edit.
            let mut reference = format!("{}{}", location.origin, location.pathname);
            if !text.is_empty() {
                reference.push('?');
                reference.push_str(&query.replace('#', "%23"));
            }
            if let Some(fragment) = &location.source.fragment {
                reference.push('#');
                reference.push_str(fragment);
            }
            (reference, LocationOperation::Search)
        } else {
            (text, LocationOperation::Assign)
        };
        self.queue_navigation(&reference, operation)
    }

    pub(super) fn location_call(&mut self, method: &str, args: &[Value]) -> Result<Value, String> {
        match method {
            "toString" => return self.location_property("href"),
            "assign" | "replace" => {
                let value = args.first().ok_or("Location navigation needs a URL.")?;
                let reference = self.text(value)?;
                let operation = if method == "replace" {
                    LocationOperation::Replace
                } else {
                    LocationOperation::Assign
                };
                self.queue_navigation(&reference, operation)?;
            }
            "reload" => {
                let reference = self
                    .state
                    .location
                    .as_ref()
                    .ok_or("Location is unavailable.")?
                    .href
                    .clone();
                self.queue_navigation(&reference, LocationOperation::Reload)?;
            }
            _ => return Err(format!("Location method {method:?} is not supported.")),
        }
        Ok(Value::Undefined)
    }

    pub(super) fn document_cookie(&mut self) -> Result<Value, String> {
        let state = &mut *self.state;
        let text = match state.location.as_ref().and_then(|l| l.source.url.as_ref()) {
            Some(url) => cookies_of(&mut state.cookies, url).read(url),
            None => String::new(),
        };
        self.string(&text)
    }

    pub(super) fn set_document_cookie(&mut self, value: &Value) -> Result<(), String> {
        let text = self.text(value)?;
        let state = &mut *self.state;
        let Some(url) = state.location.as_ref().and_then(|l| l.source.url.as_ref()) else {
            // Cookie-averse local/about documents do not acquire network state.
            return Ok(());
        };
        if let Err(reason) = cookies_of(&mut state.cookies, url).write(url, &text) {
            // Like a browser cookie setter, policy-rejected assignments do not
            // throw or expose cookie values through the diagnostic report.
            self.state
                .log(&format!("Document cookie declined: {reason}"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(source: &str) -> Page {
        run_from("https://www.example.test/find?q=old#start", source)
    }

    fn run_from(address: &str, source: &str) -> Page {
        let mut doc = crate::html::parse("<html><head></head><body></body></html>");
        doc.scripting_enabled = true;
        let mut forms = Forms::new(&doc);
        let mut page = Page::for_test();
        page.set_location(
            &crate::navigation::address(
                address,
                &Location::home(),
            )
            .unwrap(),
        );
        page.start(
            &mut doc,
            &mut forms,
            &[Script {
                node: 0,
                source: source.into(),
                label: "navigation fixture".into(),
            }],
        );
        page
    }

    #[test]
    fn location_requests_preserve_current_document_until_app_commit() {
        for statement in [
            "location='/search?q=test';",
            "window.location='/search?q=test';",
            "document.location='/search?q=test';",
            "location.href='/search?q=test';",
            "location.assign({toString(){return '/search?q=test';}});",
            "location.replace('/search?q=test');",
        ] {
            let mut page = run(&format!("{statement}if(location.href!=='https://www.example.test/find?q=old#start')throw Error('premature commit');"));
            assert_eq!(page.error_count(), 0, "{}\n{}", statement, page.report());
            let request = page.take_navigation().unwrap();
            assert_eq!(
                request.target.display(),
                "https://www.example.test/search?q=test"
            );
            // These assignments execute before complete loading. Explicit
            // replace and unactivated auto both replace this bridge document.
            assert!(request.replace, "{statement}");
            assert!(!request.reload);
        }
        let mut page = run("location.search='?q=next';");
        assert_eq!(
            page.take_navigation().unwrap().target.display(),
            "https://www.example.test/find?q=next#start"
        );
        let mut page = run("location.hash='#end';");
        assert_eq!(
            page.take_navigation().unwrap().target.display(),
            "https://www.example.test/find?q=old#end"
        );
        let mut page = run("location.hash='#start';");
        assert!(page.take_navigation().is_none());
        let mut page = run("location.hash='';");
        let empty = page.take_navigation().unwrap().target;
        assert_eq!(empty.display(), "https://www.example.test/find?q=old#");
        let mut page = run_from(&empty.display(), "location.search='?next=#value';");
        assert_eq!(page.take_navigation().unwrap().target.display(), "https://www.example.test/find?next=%23value#");
        assert!(run_from("https://www.example.test/find", "location.hash='#';").take_navigation().is_none());
        let mut page = run("location.reload();");
        let request = page.take_navigation().unwrap();
        assert!(request.reload && request.replace);
        assert_eq!(
            request.target.display(),
            "https://www.example.test/find?q=old#start"
        );
    }

    fn deferred(source: &str) -> (crate::html::Document, Forms, Page) {
        let mut doc = crate::html::parse("<html><body><button id=b>Go</button></body></html>");
        doc.scripting_enabled = true;
        let mut forms = Forms::new(&doc);
        let mut page = Page::for_test();
        page.set_location(&crate::navigation::address(
            "https://www.example.test/bridge", &Location::home()).unwrap());
        page.start_before_load(&mut doc, &mut forms,
            &[Script { node: 0, source: source.into(), label: "history fixture".into() }],
            &crate::csp::PolicySet::default());
        assert_eq!(page.error_count(), 0, "{}", page.report());
        (doc, forms, page)
    }

    #[test]
    fn automatic_history_handling_is_captured_before_complete_loading() {
        for source in [
            "location.assign('/destination');",
            "document.addEventListener('DOMContentLoaded',function(){location.assign('/destination');});",
            "window.onload=function(){if(document.readyState!=='complete')throw Error('ready');location.assign('/destination');};",
            "window.onload=function(){Promise.resolve().then(function(){location.assign('/destination');});};",
        ] {
            let (mut doc, mut forms, mut page) = deferred(source);
            page.finish_loading(&mut doc, &mut forms);
            assert_eq!(page.error_count(), 0, "{source} {}", page.report());
            assert!(page.state.document_complete);
            assert!(page.take_navigation().unwrap().replace, "{source}");
        }
    }

    #[test]
    fn completed_document_assign_pushes_but_explicit_replace_still_replaces() {
        for (method, replacement) in [("assign", false), ("replace", true)] {
            let (mut doc, mut forms, mut page) = deferred(&format!(
                "document.addEventListener('probe',function(){{location.{method}('/destination');}});"));
            page.finish_loading(&mut doc, &mut forms);
            page.begin_job();
            page.dispatch_to(&mut doc, &mut forms, DOCUMENT, "probe", false, false);
            assert_eq!(page.error_count(), 0, "{}", page.report());
            assert_eq!(page.take_navigation().unwrap().replace, replacement);
        }
    }

    #[test]
    fn top_level_https_location_crosses_origins_only_on_commit() {
        for (statement, replace) in [
            ("window.location = target;", false),
            ("document.location = target;", false),
            ("location.href = target;", false),
            ("location.assign({toString:function(){return target;}});", false),
            ("location.replace(target);", true),
        ] {
            let (mut doc, mut forms, mut page) = deferred(&format!(
                "window.onload = function () {{
                    var target = 'https://other.test/next?q=1#part', before = location.href;
                    setTimeout(function () {{
                        {statement}
                        if (location.href !== before || document.URL !== before) throw 'premature commit';
                    }}, 3000);
                }};"
            ));
            page.set_history_context(HistoryData::Null, true, 1);
            page.finish_loading(&mut doc, &mut forms);
            assert!(!page.has_navigation_request());
            let due = page.state.timers.deadline().unwrap();
            let outcome = page.poll_timer_at(&mut doc, &mut forms, due).unwrap();
            assert_eq!(outcome.errors, 0, "{statement}\n{}", page.report());
            assert_eq!(page.state.location.as_ref().unwrap().href, "https://www.example.test/bridge");
            let request = page.take_navigation().unwrap();
            assert_eq!(request.target.display(), "https://other.test/next?q=1#part");
            assert_eq!(request.replace, replace);
            assert!(!request.reload);
            assert!(matches!(request.request, crate::http::Request::Get));
            assert!(request.form_policy.is_none());
        }
    }

    #[test]
    fn stale_document_timer_cannot_request_a_cross_origin_navigation() {
        let (mut doc, mut forms, mut page) = deferred(
            "setTimeout(function () { location.href = 'https://other.test/next'; }, 3000);",
        );
        page.set_history_context(HistoryData::Null, true, 1);
        page.finish_loading(&mut doc, &mut forms);
        let active = page.state.history.active.as_ref().unwrap().clone();
        active.borrow_mut().update(
            crate::session_history::Entry {
                location: crate::navigation::address(
                    "https://www.example.test/new", &Location::home(),
                ).unwrap(),
                document: 1,
                request: crate::http::Request::Get,
                scroll: 0,
                scroll_restoration: Default::default(),
                data: HistoryData::Null,
            },
            false,
        ).unwrap();
        let due = page.state.timers.deadline().unwrap();
        let outcome = page.poll_timer_at(&mut doc, &mut forms, due).unwrap();
        assert_eq!(outcome.errors, 1, "{}", page.report());
        assert!(page.report().contains("fully active document"), "{}", page.report());
        assert_eq!(page.state.navigation_requests, 0);
        assert!(!page.has_navigation_request());
    }

    #[test]
    fn cross_origin_location_does_not_relax_history_or_sandbox() {
        let (mut doc, mut forms, mut page) = deferred("");
        page.set_history_context(HistoryData::Null, true, 1);
        page.finish_loading(&mut doc, &mut forms);
        let result = page.console_eval(&mut doc, &mut forms, r#"
            var failures = 0, target = 'https://other.test/next';
            try { history.pushState(1, '', target); } catch (e) { if (e.name === 'SecurityError') failures++; }
            try { history.replaceState(2, '', target); } catch (e) { if (e.name === 'SecurityError') failures++; }
            if (failures !== 2 || history.length !== 1 || history.state !== null) throw 'history changed';
        "#);
        assert_eq!(result.errors, 0, "{}", page.report());
        page.state.dynamic.policy.add_header("sandbox allow-scripts");
        let result = page.console_eval(&mut doc, &mut forms, "location.assign(target);");
        assert_eq!(result.errors, 1, "{}", page.report());
        assert!(page.report().contains("sandbox"), "{}", page.report());
        assert_eq!(page.state.navigation_requests, 0);
        assert!(!page.has_navigation_request());
    }

    #[test]
    fn location_component_edits_and_reload_preserve_network_like_paths() {
        let address = "https://www.example.test//other.test/next?q=1#part";
        for (statement, suffix) in [
            ("location.search = '?q=2';", "?q=2#part"),
            ("location.hash = '#new';", "?q=1#new"),
            ("location.reload();", "?q=1#part"),
        ] {
            let mut page = run_from(address, statement);
            assert_eq!(page.error_count(), 0, "{statement}\n{}", page.report());
            assert_eq!(
                page.take_navigation().unwrap().target.display(),
                format!("https://www.example.test//other.test/next{suffix}")
            );
        }
    }

    #[test]
    fn child_cannot_redirect_the_main_location_across_origins() {
        for operation in [
            "loc.href = target;",
            "loc.assign(target);",
            "replace.call(loc, target);",
        ] {
            let mut page = run(&format!(
                "var frame=document.createElement('iframe'); frame.hidden=true;
                 document.body.appendChild(frame);
                 var child=frame.contentWindow.Function('loc','replace','target',{operation:?});
                 location.assign('/keep');
                 child(location, location.replace, 'https://other.test/next');"
            ));
            assert_eq!(page.error_count(), 1, "{operation}\n{}", page.report());
            assert!(page.report().contains("Cross-origin Location"), "{}", page.report());
            assert_eq!(page.state.navigation_requests, 1);
            assert_eq!(
                page.take_navigation().unwrap().target.display(),
                "https://www.example.test/keep"
            );
        }
    }

    #[test]
    fn transient_activation_is_native_bounded_and_not_synthetic_dispatch() {
        let handler = "document.addEventListener('keydown',function(){location.assign('/destination');});";
        let (mut doc, mut forms, mut page) = deferred(handler);
        page.begin_job();
        page.keyboard(&mut doc, &mut forms, KeyboardInput {
            down: true, key: "Enter".into(), code: "Enter".into(), ..KeyboardInput::default()
        });
        assert_eq!(page.error_count(), 0, "{}", page.report());
        assert!(!page.take_navigation().unwrap().replace);
        assert!(page.state.has_transient_activation(Instant::now()));
        page.state.last_activation = Some(Instant::now() - TRANSIENT_ACTIVATION);
        page.begin_job();
        page.dispatch_to(&mut doc, &mut forms, DOCUMENT, "keydown", false, false);
        assert!(page.take_navigation().unwrap().replace);
        assert!(!page.state.has_transient_activation(Instant::now()));

        let mut page = run("document.addEventListener('click',function(){location.assign('/destination');});var e=document.createEvent('Event');e.initEvent('click',false,false);document.dispatchEvent(e); ");
        assert_eq!(page.error_count(), 0, "{}", page.report());
        assert!(page.state.last_activation.is_none());
        assert!(page.take_navigation().unwrap().replace);

        let (mut doc, mut forms, mut page) = deferred(handler);
        page.begin_job();
        page.keyboard(&mut doc, &mut forms, KeyboardInput {
            down: true, key: "Escape".into(), code: "Escape".into(), ..KeyboardInput::default()
        });
        assert!(page.state.last_activation.is_none());
        assert!(page.take_navigation().unwrap().replace);
    }

    #[test]
    fn saved_location_methods_use_incumbent_activation_not_owner_activation() {
        for operation in ["loc.assign('/destination');", "loc.href='/destination';",
            "assign.call(loc,'/destination');"] {
            for created_after_input in [false, true] {
                let (mut doc, mut forms, mut page) = deferred("");
                if created_after_input {page.notify_user_activation();}
                let result = page.console_eval(&mut doc, &mut forms, &format!(
                    "var f=document.createElement('iframe');f.hidden=true;document.body.appendChild(f);var child=f.contentWindow.Function('loc','assign',{:?});", operation));
                assert_eq!(result.errors, 0, "{}", page.report());
                if !created_after_input {page.notify_user_activation();}
                let result = page.console_eval(&mut doc, &mut forms,
                    "child(location,location.assign);");
                assert_eq!(result.errors, 0, "{operation} {}", page.report());
                // Existing same-origin descendants receive native activation;
                // a Window created after the input does not inherit it merely
                // by calling an activated owner's saved Location operation.
                assert_eq!(page.take_navigation().unwrap().replace, created_after_input,
                    "{operation}; created_after_input={created_after_input}");
                let result = page.console_eval(&mut doc, &mut forms,
                    "location.assign('/root-activated');");
                assert_eq!(result.errors, 0, "{}", page.report());
                assert!(!page.take_navigation().unwrap().replace);
            }
        }
    }

    #[test]
    fn activation_survives_nested_synthetic_dispatch_but_not_new_document() {
        let (mut doc, mut forms, mut page) = deferred(
            "document.addEventListener('click',function(){location.assign('/destination');});");
        page.notify_user_activation();
        let activated_at = page.state.last_activation;
        let result = page.console_eval(&mut doc, &mut forms,
            "var e=document.createEvent('Event');e.initEvent('click',false,false);document.dispatchEvent(e); ");
        assert_eq!(result.errors, 0, "{}", page.report());
        assert_eq!(page.state.last_activation, activated_at);
        assert!(!page.take_navigation().unwrap().replace);
        page.begin_job();
        page.keyboard(&mut doc, &mut forms, KeyboardInput {
            down: false, key: "Enter".into(), ..KeyboardInput::default()
        });
        assert_eq!(page.state.last_activation, activated_at);
        page.start_before_load(&mut doc, &mut forms,
            &[Script {node:0,source:"location.assign('/new-document');".into(),label:"fresh".into()}],
            &crate::csp::PolicySet::default());
        assert!(page.state.last_activation.is_none());
        assert!(!page.state.document_complete);
        assert!(page.take_navigation().unwrap().replace);
    }

    #[test]
    fn location_network_boundary_and_navigation_allowance_remain_bounded() {
        for source in [
            "location.assign('file:///etc/passwd');",
            "location.href='javascript:throw 1';",
            "location.replace('https://user:pass@other.test/');",
            "location.assign('https://localhost/');",
            "location.href='https://127.0.0.1/';",
            "location.href='http://www.example.test/';",
            "for(var i=0;i<17;i++)location.assign('/search?q='+i);",
            "for(var i=0;i<17;i++)location.assign('https://other.test/?q='+i);",
        ] {
            let page = run(source);
            assert_eq!(page.error_count(), 1, "{}\n{}", source, page.report());
        }
        let mut insecure = run_from("http://www.example.test/", "location.assign('https://other.test/');");
        assert_eq!(insecure.error_count(), 1, "{}", insecure.report());
        assert!(insecure.take_navigation().is_none());
        let page = run("document.cookie='a=one; Path=/; Secure';if(document.cookie!=='a=one')throw Error('session cookie');document.cookie='a=; Path=/; Max-Age=0; Secure';if(document.cookie!=='')throw Error('deletion');");
        assert_eq!(page.error_count(), 0, "{}", page.report());
    }
}
