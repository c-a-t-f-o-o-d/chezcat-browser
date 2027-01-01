//! App-owned execution of document requests. JavaScript never holds a network
//! socket or destroys its own realm. Background workers fetch bounded classic
//! scripts; the App returns results to the issuing document.

use super::*;
use crate::scripting::ScriptOrder;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool,AtomicUsize, Ordering};
use crate::script_storage::Lease;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

struct Job {
    epoch: u64,
    request: ScriptOrder,
    blocking: Arc<crate::blocking::Policy>,
    network: crate::network_trace::Trace,
    /// Set for a file that the markup names.
    load: Option<loader::LoadNetwork>,
    cancel: Arc<AtomicBool>,
    side: loader::numbered::Side,
    _storage:Option<Lease>,
}

impl Job {
    fn payload_bytes(&self) -> usize {
        self.request.payload_bytes().saturating_add(self.blocking.owned_bytes())
            .saturating_add(4 * std::mem::size_of::<usize>() + std::mem::size_of::<AtomicBool>())
    }
}

struct Completion {
    epoch: u64,
    number: u64,
    result: Result<loader::Script,ScriptFailure>,
    events: Vec<String>,
    _storage:Option<Lease>,
}

/// The last place takes only scripts that the parser waits for, so that slow
/// ones that nothing waits for cannot hold up the page.
const PLACES: usize = loader::BACKGROUND_FETCH_PARALLELISM + 1;

struct Shared {
    queue: VecDeque<Job>,
    completed: VecDeque<Completion>,
    payload_used:Arc<AtomicUsize>,
    active: [Option<Arc<AtomicBool>>; PLACES],
    stopping: bool,
    wake: loader::Wake,
}

#[derive(Debug)]
enum ScriptFailure {Message(String),Storage}
impl ScriptFailure {
    fn into_message(self)->String{match self{Self::Message(error)=>error,Self::Storage=>"Dynamic script completion storage exhausted.".into()}}
}
fn worker_storage(state:&Shared)->usize {
    state.queue.capacity().saturating_mul(std::mem::size_of::<Job>())
        .saturating_add(state.completed.capacity().saturating_mul(std::mem::size_of::<Completion>()))
        .saturating_add(state.payload_used.load(Ordering::Acquire))
}
fn completion_payload(completion:&Completion)->usize {
    let result=match &completion.result{Ok(script)=>script.payload_bytes(),Err(ScriptFailure::Message(error))=>error.capacity(),Err(ScriptFailure::Storage)=>0};
    completion.events.iter().fold(result.saturating_add(completion.events.capacity()*std::mem::size_of::<String>()),|bytes,event|bytes.saturating_add(event.capacity()))
}
fn reserve_worker_queue<T>(queue:&mut VecDeque<T>,needed:usize,available:usize)->Result<(),String> {
    let before=queue.capacity();if needed<=before{return Ok(());}
    let slot=std::mem::size_of::<T>();let growth=before.max(4).max(needed-before).min(available/slot);
    let capacity=before.checked_add(growth).filter(|capacity|*capacity>=needed).ok_or("Dynamic script worker storage exhausted.")?;
    let mut next=VecDeque::new();next.try_reserve_exact(capacity).map_err(|_|"Could not reserve dynamic script worker queue.")?;
    if next.capacity().saturating_sub(before).saturating_mul(slot)>available{return Err("Allocated script worker backing exceeds allowance.".into());}
    next.append(queue);*queue=next;Ok(())
}
impl Shared {
    fn complete(&mut self,mut completion:Completion,limit:usize) {
        // Submit reserves every future completion slot. Storage refusal uses an
        // inline typed fault, requiring no allocation when the budget is full.
        assert!(self.completed.len()<self.completed.capacity(),"Admitted script completion requires a reserved slot");
        let metadata=self.queue.capacity()*std::mem::size_of::<Job>()+self.completed.capacity()*std::mem::size_of::<Completion>();
        match Lease::new(self.payload_used.clone(),completion_payload(&completion),limit.saturating_sub(metadata)) {
            Ok(storage)=>completion._storage=Some(storage),
            Err(_)=>{completion.result=Err(ScriptFailure::Storage);completion.events=Vec::new();}
        }
        self.completed.push_back(completion);
    }
}

pub(super) struct Worker {
    state: Arc<(Mutex<Shared>, Condvar)>,
}

impl Worker {
    fn new(
        wake: loader::Wake,
        trust: Arc<crate::trust::Store>,
        cookies: Arc<crate::cookies::Session>,
    ) -> Result<Self, String> {
        let state = Arc::new((
            Mutex::new(Shared {
                queue: VecDeque::new(),
                completed: VecDeque::new(),
                payload_used:Arc::new(AtomicUsize::new(0)),
                active: Default::default(),
                stopping: false,
                wake,
            }),
            Condvar::new(),
        ));
        for slot in 0..PLACES {
            let shared = state.clone();
            let trust = trust.clone();
            let cookies = cookies.clone();
            let worker = std::thread::Builder::new()
                .name(format!("script-loader-{slot}"))
                .spawn(move || Self::load(shared, slot, &trust, &cookies));
            if let Err(error) = worker {
                if slot == 0 {
                    return Err(format!("Cannot start script loader: {error}"));
                }
                // A previously spawned worker can still service this queue.
                break;
            }
        }
        Ok(Self { state })
    }

    fn load(
        shared: Arc<(Mutex<Shared>, Condvar)>,
        slot: usize,
        trust: &crate::trust::Store,
        cookies: &Arc<crate::cookies::Session>,
    ) {
        loop {
            let (job, source_limit, reservation) = {
                let mut guard = shared.0.lock().unwrap();
                loop {
                    if guard.stopping { return; }
                    let first = guard.queue.iter().position(|job| job.request.awaited)
                        .or((slot < loader::BACKGROUND_FETCH_PARALLELISM && !guard.queue.is_empty()).then_some(0));
                    if let Some((at, next)) = first.and_then(|at| guard.queue.get(at).map(|job| (at, job))) {
                        let storage_limit = next.request.storage_limit;
                        let desired = next.request.source_limit;
                        let available = storage_limit.saturating_sub(worker_storage(&guard));
                        // Let another active decode release its reservation before
                        // reducing the allowance of an already queued script.
                        if available >= desired || guard.active.iter().all(Option::is_none) {
                            let limit = available.min(desired);
                            let metadata = guard.queue.capacity() * std::mem::size_of::<Job>()
                                + guard.completed.capacity() * std::mem::size_of::<Completion>();
                            let used = guard.payload_used.clone();
                            let reservation = if limit == 0 {
                                Lease::empty(used)
                            } else {
                                Lease::new(used, limit, storage_limit - metadata)
                                    .expect("Active script source allowance is available under the worker lock")
                            };
                            let job = guard.queue.remove(at).unwrap();
                            guard.active[slot] = Some(job.cancel.clone());
                            break (job, limit, reservation);
                        }
                    }
                    guard = shared.1.wait(guard).unwrap();
                }
            };
            let mut events = Vec::new();
            let result = fetch(&job, source_limit, trust, cookies.clone(), &mut events);
            let wake = {
                let mut guard = shared.0.lock().unwrap();
                guard.active[slot] = None;
                drop(reservation);
                if guard.stopping { return; }
                if !job.cancel.load(Ordering::Relaxed) {
                    let limit = job.request.storage_limit;
                    guard.complete(Completion {
                        epoch: job.epoch,
                        number: job.request.number,
                        result: result.map_err(ScriptFailure::Message),
                        events,
                        _storage: None,
                    }, limit);
                }
                shared.1.notify_all();
                guard.wake.clone()
            };
            wake();
        }
    }

    fn submit(&self,mut job:Job)->Result<(),String> {
        let mut state = self.state.0.lock().unwrap();
        if state.stopping{return Err("Dynamic script worker is stopping.".into());}
        let limit=job.request.storage_limit;
        let metadata=state.queue.capacity()*std::mem::size_of::<Job>()+state.completed.capacity()*std::mem::size_of::<Completion>();
        let payload=job.payload_bytes();
        job._storage=Some(Lease::new(state.payload_used.clone(),payload,limit.saturating_sub(metadata))?);
        let active = state.active.iter().flatten().filter(|cancel| !cancel.load(Ordering::Relaxed)).count();
        let completions=state.completed.len().checked_add(state.queue.len()).and_then(|count|count.checked_add(active)).and_then(|count|count.checked_add(1)).ok_or("Dynamic script completion size overflow.")?;
        let minimum=completions.saturating_sub(state.completed.capacity()).checked_mul(std::mem::size_of::<Completion>()).ok_or("Dynamic script completion storage overflow.")?;
        let available=limit.saturating_sub(worker_storage(&state)).checked_sub(minimum).ok_or("Dynamic script completion backing exhausted.")?;
        let needed=state.queue.len().checked_add(1).ok_or("Dynamic script queue size overflow.")?;
        reserve_worker_queue(&mut state.queue,needed,available)?;
        let available=limit.saturating_sub(worker_storage(&state));
        reserve_worker_queue(&mut state.completed,completions,available)?;
        state.queue.push_back(job);
        // Not every place takes every script.
        self.state.1.notify_all();
        Ok(())
    }

    pub(super) fn set_wake(&self, wake: loader::Wake) {
        self.state.0.lock().unwrap().wake = wake;
    }

    fn poll(&self) -> Option<Completion> {
        let (result, wake) = {
            let mut state = self.state.0.lock().unwrap();
            let result = state.completed.pop_front();
            let wake = (!state.completed.is_empty()).then(|| state.wake.clone());
            (result, wake)
        };
        if let Some(wake) = wake {
            wake();
        }
        result
    }

    fn cancel(&self) {
        let mut state = self.state.0.lock().unwrap();
        for cancel in state.active.iter().flatten() { cancel.store(true, Ordering::Relaxed); }
        state.queue=VecDeque::new();
        state.completed=VecDeque::new();
    }
}

#[cfg(test)]
impl Worker {
    pub(crate) fn retirement_probe(&self) -> impl Fn() -> bool + 'static {
        let state = Arc::downgrade(&self.state);
        move || state.upgrade().is_none()
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel();
        self.state.0.lock().unwrap().stopping = true;
        self.state.1.notify_all();
    }
}

#[cfg(test)]
mod completion_tests {
    use super::*;
    fn request()->ScriptOrder {
        ScriptOrder{number:1,node:1,policy_node:1,insertion:crate::csp::ScriptInsertion::Parser,target:Location::home(),origin:Location::home(),nonce:None,
            policy:Arc::new(crate::csp::PolicySet::default()),cors_mode:crate::http::CorsSettingsMode::NoCors,integrity:None,fallback_encoding:crate::text_codec::Encoding::UTF8,
            source_limit:crate::javascript::limits::BROWSER_CAPACITIES.source_bytes,error:None,
            storage_limit:crate::javascript::limits::BROWSER_CAPACITIES.script_storage_bytes,
            from_markup:false,awaited:false}
    }
    fn completion(source:&str)->Completion {
        Completion{epoch:1,number:1,result:Ok(loader::Script{node:1,source:source.into(),label:"bounded completion".into()}),events:Vec::new(),_storage:None}
    }
    #[test]
    fn completed_script_payload_is_bounded_and_stays_charged_across_ui_poll_and_cancel() {
        let worker=Worker{state:Arc::new((Mutex::new(Shared{queue:VecDeque::new(),completed:VecDeque::with_capacity(4),payload_used:Arc::new(AtomicUsize::new(0)),active:Default::default(),stopping:false,wake:Arc::new(||{})}),Condvar::new()))};
        let first=completion("abc");let first_bytes=completion_payload(&first);let second=completion("12345");let second_bytes=completion_payload(&second);
        let limit={let mut state=worker.state.0.lock().unwrap();let limit=worker_storage(&state)+first_bytes+second_bytes;
            state.complete(first,limit);state.complete(second,limit);state.complete(completion("overflow"),limit);
            assert_eq!(state.payload_used.load(Ordering::Acquire),first_bytes+second_bytes);assert_eq!(state.completed.len(),3);
            assert!(matches!(state.completed[2].result,Err(ScriptFailure::Storage)));limit};
        let active=worker.poll().unwrap();assert_eq!(active.result.as_ref().unwrap().source,"abc");
        assert_eq!(worker.state.0.lock().unwrap().payload_used.load(Ordering::Acquire),first_bytes+second_bytes);
        worker.cancel();assert_eq!(worker.state.0.lock().unwrap().payload_used.load(Ordering::Acquire),first_bytes);
        drop(active);assert_eq!(worker.state.0.lock().unwrap().payload_used.load(Ordering::Acquire),0);
        let mut state=worker.state.0.lock().unwrap();let available=limit.saturating_sub(worker_storage(&state));reserve_worker_queue(&mut state.completed,1,available).unwrap();
        state.complete(completion("recovered"),limit);assert!(state.completed[0].result.is_ok());
    }
    fn worker()->Worker {
        Worker{state:Arc::new((Mutex::new(Shared{queue:VecDeque::new(),completed:VecDeque::new(),payload_used:Arc::new(AtomicUsize::new(0)),active:Default::default(),stopping:false,wake:Arc::new(||{})}),Condvar::new()))}
    }
    fn job(request:ScriptOrder,epoch:u64)->Job {
        Job{side:loader::numbered::Side::TEST,epoch,request,blocking:Arc::new(crate::blocking::Policy::default()),network:crate::network_trace::Trace::default(),load:None,cancel:Arc::new(AtomicBool::new(false)),_storage:None}
    }
    #[test]
    fn dynamic_classic_script_csp_path_applies_only_before_redirect() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let server_stop = stop.clone();
        let port = listener.local_addr().unwrap().port();
        let origin = crate::url::parse(&format!("http://localhost:{port}/assets/entry.js")).unwrap().0;
        let source = format!("script-src http://localhost:{port}/assets/entry.js");
        let server = std::thread::spawn(move || {
            let mut seen = Vec::new();
            let deadline = Instant::now() + Duration::from_secs(15);
            while seen.len() < 2 && !server_stop.load(Ordering::Relaxed) && Instant::now() < deadline {
                let (mut stream, _) = match listener.accept() {
                    Ok(value) => value,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(10));
                        continue;
                    }
                    Err(error) => panic!("{error}"),
                };
                stream.set_nonblocking(false).unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                let mut head = Vec::new(); let mut byte = [0];
                while !head.ends_with(b"\r\n\r\n") {
                    assert_eq!(stream.read(&mut byte).unwrap(), 1);
                    head.push(byte[0]);
                    assert!(head.len() < 16384);
                }
                let request = String::from_utf8(head).unwrap();
                seen.push(request.lines().next().unwrap().to_owned());
                if seen.len() == 1 {
                    stream.write_all(b"HTTP/1.1 302 Found\r\nLocation: /other/actual.js\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                } else {
                    stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/javascript\r\nContent-Length: 2\r\nConnection: close\r\n\r\n1;").unwrap();
                }
            }
            seen
        });
        let location = Location { url: Some(origin), path: None, root: None, fragment: None };
        let mut policy = crate::csp::PolicySet::new(&location);
        policy.add_header(&source);
        let mut request = request();
        {
            request.target = location.clone();
            request.origin = location;
            request.policy = Arc::new(policy);
        }
        let trust = crate::trust::Store::unconfigured();
        let cookies = Arc::new(crate::cookies::Session::default());
        let result = fetch(&job(request, 1), 1024, &trust, cookies, &mut Vec::new());
        stop.store(true, Ordering::Relaxed);
        let seen = server.join().unwrap();
        if seen.len() == 1 {
            assert!(result.as_ref().err().is_some_and(|error| error.contains("Content Security Policy")),
                "unexpected first-hop failure: {:?}", result.as_ref().err());
        }
        assert_eq!(seen, ["GET /assets/entry.js HTTP/1.1", "GET /other/actual.js HTTP/1.1"]);
        assert_eq!(result.unwrap().source, "1;");
    }

    #[test]
    fn dynamic_script_activity_omits_secret_url_parts_after_success() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = crate::url::parse(&format!(
            "http://{}/private/reset-token.js?credential=hidden",
            listener.local_addr().unwrap()
        )).unwrap().0;
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut head = Vec::new();
            let mut byte = [0];
            while !head.ends_with(b"\r\n\r\n") {
                assert_eq!(stream.read(&mut byte).unwrap(), 1);
                head.push(byte[0]);
                assert!(head.len() < 16384);
            }
            let request = String::from_utf8(head).unwrap();
            assert!(request.starts_with("GET /private/reset-token.js?credential=hidden HTTP/1.1"));
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/javascript\r\nContent-Length: 2\r\nConnection: close\r\n\r\n1;").unwrap();
        });
        let mut request = request();
        let location = Location { url: Some(url), path: None, root: None, fragment: None };
        request.target = location.clone(); request.origin = location;
        let trust = crate::trust::Store::unconfigured();
        let cookies = Arc::new(crate::cookies::Session::default());
        let mut events = Vec::new();
        let result = fetch(&job(request, 1), 1024, &trust, cookies, &mut events).unwrap();
        server.join().unwrap();
        assert_eq!(result.source, "1;");
        let activity = events.join("\n");
        assert!(activity.contains("DYNAMIC SCRIPT"));
        assert!(activity.contains("/[path omitted]?[query omitted]"), "{activity}");
        assert!(!activity.contains("reset-token") && !activity.contains("credential=hidden"), "{activity}");
    }

    #[test]
    fn dynamic_script_mime_uses_last_valid_content_type_field() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = crate::url::parse(&format!("http://{}/source.js", listener.local_addr().unwrap())).unwrap().0;
        let server = std::thread::spawn(move || {
            for types in [
                "Content-Type: text/javascript\r\nContent-Type: text/html\r\n",
                "Content-Type: text/html\r\nContent-Type: text/javascript\r\n",
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut head = Vec::new(); let mut byte = [0];
                while !head.ends_with(b"\r\n\r\n") {
                    assert_eq!(stream.read(&mut byte).unwrap(), 1);
                    head.push(byte[0]); assert!(head.len() < 16384);
                }
                let response = format!("HTTP/1.1 200 OK\r\n{types}Content-Length: 2\r\nConnection: close\r\n\r\n1;");
                stream.write_all(response.as_bytes()).unwrap();
            }
        });
        let mut request = request();
        let location = Location { url: Some(url), path: None, root: None, fragment: None };
        request.target = location.clone(); request.origin = location;
        let trust = crate::trust::Store::unconfigured();
        let cookies = Arc::new(crate::cookies::Session::default());
        assert!(fetch(&job(request.clone(), 1), 1024, &trust, cookies.clone(), &mut Vec::new()).is_err());
        assert_eq!(fetch(&job(request, 1), 1024, &trust, cookies, &mut Vec::new()).unwrap().source, "1;");
        server.join().unwrap();
    }

    #[test]
    fn dynamic_script_encoded_input_can_exceed_decoded_allowance_and_refusal_recovers() {
        use std::io::{Read,Write};
        use std::net::TcpListener;
        let listener=TcpListener::bind("127.0.0.1:0").unwrap();
        let url=crate::url::parse(&format!("http://{}/source.js",listener.local_addr().unwrap())).unwrap().0;
        let server=std::thread::spawn(move||{
            for _ in 0..4 {
                let (mut stream,_)=listener.accept().unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut head=Vec::new();let mut byte=[0];
                while !head.ends_with(b"\r\n\r\n"){assert_eq!(stream.read(&mut byte).unwrap(),1);head.push(byte[0]);assert!(head.len()<16384);}
                stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/javascript\r\nContent-Length: 6\r\nConnection: close\r\n\r\n\xff\xfe1\0;\0").unwrap();
            }
        });
        let mut request=request();
        let location=Location{url:Some(url),path:None,root:None,fragment:None};
        request.target=location.clone();request.origin=location.clone();
        let trust=crate::trust::Store::unconfigured();
        let cookies=Arc::new(crate::cookies::Session::default());
        const MATCHING: &str = "sha256-uogvv/RFI15ohqKqAI3Kc6QQwAcaTfMTKzJBSdQwNRM=";
        for (limit, integrity) in [(2, "sha256-wrong"), (2, MATCHING), (1, MATCHING), (2, MATCHING)] {
            request.integrity = Some(integrity.to_owned());
            let result=fetch(&job(request.clone(),1),limit,&trust,cookies.clone(),&mut Vec::new());
            assert_eq!(loader::page_decode::tests::seen(),["Script on page-decode"]);
            if integrity == "sha256-wrong" {
                assert!(result.err().unwrap().contains("Subresource Integrity digest did not match"));
            }
            else if limit==1 { assert!(result.err().unwrap().contains("Decoded text exceeds")); }
            else {let script=result.unwrap();assert_eq!(script.source,"1;");assert_eq!(script.label.as_str(),location.display());assert_eq!(script.label.error_visibility(),crate::javascript::ClassicErrorVisibility::Report);}
        }
        server.join().unwrap();
    }
    #[test]
    fn dynamic_script_integrity_is_captured_when_the_element_is_prepared() {
        let mut document = crate::html::parse("<body></body>");
        document.scripting_enabled = true;
        let mut forms = crate::forms::Forms::new(&document);
        let mut page = crate::scripting::Page::for_test();
        let origin = crate::navigation::address("https://example.test/", &Location::home()).unwrap();
        page.set_location(&origin);
        page.set_resource_base(&origin);
        let sources = [loader::Script {
            node: 0,
            label: "script integrity capture".into(),
            source: r#"
var script = document.createElement('script');
script.src = '/prepared.js';
script.integrity = 'sha256-original';
document.body.appendChild(script);
script.integrity = 'sha256-replacement';
"#.into(),
        }];
        let outcome = page.start(&mut document, &mut forms, &sources);
        assert_eq!(outcome.errors, 0, "{}", page.report());
        let mut requests = page.take_script_orders();
        let request = requests.pop().expect("prepared classic script");
        assert_eq!(request.integrity.as_deref(), Some("sha256-original"));
        assert_eq!(document.attr(request.node, "integrity"), Some("sha256-replacement"));
        assert!(requests.is_empty());
    }

    #[test]
    fn dynamic_script_worker_exceeds_old_queue_count_and_preserves_fifo_with_actual_owned_storage() {
        let worker=worker();let request=request();let limit=request.storage_limit;
        for epoch in 0..6000{worker.submit(job(request.clone(),epoch)).unwrap();}
        {let mut state=worker.state.0.lock().unwrap();assert_eq!(state.queue.len(),6000);assert!(state.completed.capacity()>=6000);
            while let Some(job)=state.queue.pop_front(){let source=job.epoch.to_string();state.complete(Completion{epoch:job.epoch,number:job.request.number,result:Ok(loader::Script{node:1,source,label:String::new().into()}),events:Vec::new(),_storage:None},limit);}
            assert!(worker_storage(&state)<=limit);}
        for epoch in 0..6000{let completion=worker.poll().unwrap();assert_eq!(completion.epoch,epoch);assert_eq!(completion.result.as_ref().unwrap().source,epoch.to_string());}
        assert_eq!(worker.state.0.lock().unwrap().payload_used.load(Ordering::Acquire),0);
        worker.cancel();assert_eq!(worker_storage(&worker.state.0.lock().unwrap()),0);
    }
    #[test]
    fn dynamic_script_worker_one_complete_job_and_completion_fit_exactly_and_refusal_keeps_admitted_job() {
        let worker=worker();let mut request=request();let candidate=job(request.clone(),1);
        let payload=candidate.payload_bytes();drop(candidate);
        let exact=payload+std::mem::size_of::<Job>()+std::mem::size_of::<Completion>();
        request.storage_limit=exact-1;
        assert!(worker.submit(job(request.clone(),1)).is_err());assert_eq!(worker_storage(&worker.state.0.lock().unwrap()),0);
        request.storage_limit=exact;
        worker.submit(job(request.clone(),1)).unwrap();
        {let state=worker.state.0.lock().unwrap();assert_eq!(state.queue.len(),1);assert_eq!(state.queue.capacity(),1);assert_eq!(state.completed.capacity(),1);assert_eq!(worker_storage(&state),exact);}
        assert!(worker.submit(job(request.clone(),2)).is_err());assert_eq!(worker.state.0.lock().unwrap().queue.len(),1);
        worker.cancel();
        // The text of the request belongs to the window and counts there.
        request.nonce = Some("n".repeat(64));
        assert!(worker.submit(job(request.clone(), 3)).is_err());
        request.storage_limit = exact + 64;
        worker.submit(job(request, 3)).unwrap();
        worker.cancel();assert_eq!(worker_storage(&worker.state.0.lock().unwrap()),0);
    }
}

fn fetch(
    job: &Job,
    source_limit: usize,
    trust: &crate::trust::Store,
    cookies: Arc<crate::cookies::Session>,
    events: &mut Vec<String>,
) -> Result<loader::Script, String> {
    if let Some(error) = &job.request.error {
        return Err(error.clone());
    }
    let url = job
        .request
        .target
        .url
        .as_ref()
        .ok_or("Dynamic script has no HTTP URL.")?;
    let origin = job.request.policy.web_origin(&job.request.origin)
        .ok_or("Dynamic script has no HTTP document origin.")?;
    crate::http::check_classic_script_origin(&origin, url)?;
    let seen_first_hop = AtomicBool::new(false);
    let filter = |target: &crate::url::HttpUrl| {
        job.blocking.check(target)?;
        // The HTTP pool calls this once before each hop, including redirects.
        // Keep CSP authority checks on every hop; only its path rule changes.
        let redirected = seen_first_hop.swap(true, Ordering::Relaxed);
        job.request.policy.allows_script_request_redirected_with_mode(
            job.request.policy_node,
            job.request.nonce.as_deref(),
            &Location {
                url: Some(target.clone()),
                path: None,
                root: None,
                fragment: None,
            },
            job.request.insertion,
            redirected,
            job.request.cors_mode,
        )
    };
    let pool = crate::http::Pool::new(&job.cancel, trust)
        .for_page(job.side)
        .with_cookie_session(cookies, Some(origin.clone()))
        .with_network_trace(job.network.clone());
    let document_limit = crate::javascript::limits::BROWSER_CAPACITIES.source_bytes;
    let mut reservation = job.load.as_ref().map(|network| network.reserve(document_limit, &job.cancel)).transpose()?;
    let wire_limit = reservation.as_ref().map_or(document_limit, loader::NetworkReservation::limit);
    let mode = job.load.as_ref().map_or(crate::http::FetchMode::Normal, loader::LoadNetwork::mode);
    let fetched = pool.fetch(crate::http::Fetch {
        cache: mode,
        upgrade_insecure: job.request.policy.upgrades_insecure_requests(job.request.policy_node)?,
        embedder: crate::http::Embedder::of(&job.request.policy),
        ..crate::http::Fetch::file(url, &origin, crate::http::Destination::Script, "SCRIPT", job.request.cors_mode, wire_limit, &filter)
    });
    if let Some(reservation) = &mut reservation {
        let received = fetched.as_ref()
            .map_or_else(|failure| failure.received_bytes, |response| response.body.len());
        reservation.charge(received);
    }
    drop(reservation);
    let response = fetched?;
    let muted_errors = response.kind == crate::http::ResponseKind::Opaque;
    let content_type = crate::http::response_content_type(&response.headers).unwrap_or("").to_owned();
    events.extend(response.events);
    if !(200..300).contains(&response.status) {
        return Err(format!(
            "HTTP {} while fetching a dynamic script.",
            response.status
        ));
    }
    if job.request.from_markup {
        loader::check_script_type(&response.headers, job.request.cors_mode == crate::http::CorsSettingsMode::NoCors
            && job.request.policy.uses_credentialless_resources() && muted_errors)?;
    } else if !loader::javascript_mime(&loader::media_type(&content_type)) {
        return Err("Dynamic external scripts require a JavaScript Content-Type.".into());
    }
    let check = || {
        if job.cancel.load(Ordering::Relaxed) { Err("Script loading canceled.".into()) } else { Ok(()) }
    };
    let source = loader::page_decode::decode(job.side, loader::page_decode::Script {
        bytes: response.body.as_slice().into(), content_type: content_type.as_str().into(), fallback: job.request.fallback_encoding, limit: source_limit,
        integrity: job.request.integrity.as_deref().map(Into::into), comparable: !muted_errors,
    }, &check)?;
    events.push(format!(
        "DYNAMIC SCRIPT node {}: loaded {} bytes from {}",
        job.request.node,
        source.len(),
        crate::http::redacted_activity_url(&response.url)
            .unwrap_or_else(|_| "[address omitted]".to_owned())
    ));
    Ok(loader::Script {
        node: job.request.node,
        source,
        label: loader::ScriptLabel::network(&response.url, muted_errors),
    })
}

impl App {
    pub(super) fn cancel_script_requests(&mut self) {
        self.cancel_script_requests_preserving_native(false);
    }

    pub(super) fn cancel_provisional_script_requests(&mut self) {
        // Native completions are suspended while navigation is provisional.
        // The old owner can still survive, so keep its author resource
        // acquisitions until a replacement commits or Stop retires it.
        let owns_native_requests = self.native_page_key().is_some_and(|owner| owner.document == self.script_epoch);
        self.cancel_script_requests_preserving_native(owns_native_requests);
    }

    fn cancel_script_requests_preserving_native(&mut self, preserve_native: bool) {
        self.apply_history_replacement();
        if preserve_native {
            self.cancel_provisional_image_requests();
        } else {
            self.cancel_stylesheet_requests();
            self.cancel_image_requests();
        }
        self.cancel_background_requests();
        if !preserve_native {
            self.cancel_classic_script_requests();
            self.cancel_native_network_requests();
        }
        if let Some(page) = &mut self.scripting {
            page.cancel_media_selection();
            page.clear_host_requests();
        }
    }

    pub(super) fn cancel_classic_script_requests(&mut self) {
        self.retire_pending_native_classic();
        if let Some(worker) = &self.dynamic_scripts {
            worker.cancel();
        }
        self.dynamic_pending = 0;
    }

    pub(super) fn script_jobs_paused(&self) -> bool {
        !self.scripts_enabled
            || !self.document.scripting_enabled
            || self.resubmission.is_some()
            || self.beforeunload.is_some()
            || self.native_history_selection_pending()
            || self.native_navigation_pending()
            || self
                .pending
                .as_ref()
                .is_some_and(|pending| !pending.committed)
    }

    /// A completed page event has drained its observer/Promise jobs. Follow the
    /// focus of the page before the next native edit.
    pub(super) fn apply_script_focus(&mut self)->bool {
        if self.script_jobs_paused(){return false;}
        let moved=self.follow_page_focus();
        let report=self.scripting.as_mut().and_then(|page|page.take_validation_report());
        if let Some(report)=report{self.apply_validation_report(report);}
        moved||report.is_some()
    }
    /// Take over a focus that the page moved itself. Its events are done.
    pub(super) fn follow_page_focus(&mut self) -> bool {
        if self.native_page_active() || !self.scripting.as_mut().is_some_and(|page| page.take_focus_move()) { return false; }
        let control = self.document.native_focus.get().filter(|node| self.forms.controls.contains_key(node));
        let next = match control {
            Some(node) => Focus::Control(node),
            None if matches!(self.focus, Focus::Control(_)) => Focus::Page,
            None => return true,
        };
        if self.focus == next { return true; }
        self.invalidate_platform_requests();
        self.select_popup = None;
        self.chrome.focus = None;
        self.focus = next;
        self.selection = None;
        self.pending_surrogate = None;
        self.menu = false;
        true
    }
    pub(super) fn apply_validation_report(&mut self,node:Option<usize>){
        if let Some(node)=node{
            let message=self.scripting.as_ref().map_or_else(||self.forms.validation_message(&self.document,node),|page|page.control_validation_report_message(&self.document,&self.forms,node)).unwrap_or_else(|error|error);
            self.error(message);self.validation_status=Some((self.script_epoch,self.status.clone()));
        }else{
            let owns=self.validation_status.as_ref().is_some_and(|(epoch,message)|*epoch==self.script_epoch&&message==&self.status);
            if owns{self.status.clear();self.failed=false;}
            self.validation_status=None;
        }
    }
    pub(super) fn process_script_requests(&mut self) -> bool {
        self.apply_media_pause();
        let effects=self.poll_media_promise_cleanup();
        self.process_script_requests_after_cleanup() | effects | self.process_native_script_requests()
    }
    fn process_script_requests_after_cleanup(&mut self) -> bool {
        if self.script_jobs_paused() {
            return false;
        }
        let base = self.scripting.as_mut().and_then(|page| if page.take_base_change() { page.document_base() } else { None });
        let history_changed = self.apply_history_replacement();
        let history_changed = self.observe_document_base(base) || history_changed;
        let scrolled = self.apply_script_scroll();
        let Some(page) = &mut self.scripting else {
            return false;
        };
        let requests = page.take_browser_requests();
        self.apply_browser_requests(requests) || scrolled || history_changed
    }

    /// The page called window.stop(). Cancel what is on its way for it. What
    /// it asked for later follows in the same batch.
    fn stop_page_requests(&mut self) {
        self.cancel_classic_script_requests();
        self.retire_admitted_native_scripts();
        if let Some(worker) = &self.dynamic_stylesheets { worker.cancel(); }
        self.pending_stylesheets = 0;
        if let Some(worker) = &self.dynamic_images { worker.cancel(); }
        self.pending_images.clear();
        self.cancel_responsive_images();
        self.cancel_background_requests();
        if self.pending.as_ref().is_some_and(|pending| pending.committed) {
            if let Some(worker) = &self.worker { worker.cancel(); }
            self.pending = None;
            self.status = "Loading stopped.".to_owned();
        }
        // Nothing holds the load event of a parsed document any more.
        if self.native_page_active() { self.finish_native_page(); }
        else if self.page_document_turn().finish_loading().is_some_and(|outcome| outcome.layout_changed) { self.reflow(); }
    }

    fn admit_script_navigation(&mut self) -> bool {
        if self.script_navigation_since.elapsed() >= Duration::from_secs(10) {
            self.script_navigation_since = Instant::now();
            self.script_navigation_count = 0;
        }
        if self.script_navigation_count >= 8 {
            if let Some(page) = &mut self.scripting {
                page.host_error(
                    "Script navigation",
                    "Automatic navigation limit reached (8 within 10 seconds).",
                );
            }
            self.show_script_errors();
            return false;
        }
        self.script_navigation_count += 1;
        true
    }

    /// Whether each request of the page says that it comes from the document
    /// of this tab, and has the content policies of that one. A request decides
    /// by its origin and its policies what it may read, and the page wrote it.
    fn requests_are_of_the_document(&self, batch: &crate::scripting::BrowserRequests) -> bool {
        let (own, policies) = (&self.location, &self.document_policy);
        let from_here = |origin: &crate::navigation::Location, target: &crate::navigation::Location| origin.same_source(own) && own.may_name(target);
        let web = |url: &crate::url::HttpUrl| own.url.as_ref().is_some_and(|own| own.same_origin(url));
        batch.scripts.iter().all(|order| from_here(&order.origin, &order.target) && order.policy.only_adds_to(policies))
            && batch.stylesheets.iter().flat_map(|(_, orders)| orders).all(|order| from_here(&order.origin, &order.target) && order.policy.only_adds_to(policies))
            && batch.images.iter().flat_map(|(_, _, orders)| orders).all(|order| from_here(&order.origin, &order.base) && order.policy.only_adds_to(policies))
            && batch.native.as_ref().is_none_or(|order| order.may_be_of(own, policies))
            && batch.navigation.as_ref().is_none_or(|next| own.may_name(&next.target)
                && next.form_policy.as_ref().map_or(!next.request.is_post(), |policy| policy.only_adds_to(policies))
                && !matches!(&next.request, crate::http::Request::FormPost { origin: Some(origin), .. } if !web(origin)))
    }

    pub(super) fn apply_browser_requests(&mut self, batch: crate::scripting::BrowserRequests) -> bool {
        if self.native_page_active() && !self.requests_are_of_the_document(&batch) {
            // The end arrives like that of any other page process.
            if let Some(process) = crate::loader::page_process::lines::to_page(self.page_side).flatten() { process.refuse(); }
            return false;
        }
        let crate::scripting::BrowserRequests {
            stopped, validation: validation_report, navigation, fragment, history_delta,
            scripts: requests, native, fetch_body_read, stylesheets, images, fonts, ..
        } = batch;
        let mut changed = self.follow_page_focus() || validation_report.is_some() || navigation.is_some() || !requests.is_empty() || native.is_some() || stopped;
        if stopped { self.stop_page_requests(); }
        if let Some(report)=validation_report{self.apply_validation_report(report);}
        if let Some(moved) = fragment {
            self.follow_fragment_move(moved);
            changed = true;
        }
        if let Some(request) = navigation {
            if self.admit_script_navigation() {
                let fragment_only = !request.reload
                    && request.form_policy.is_none()
                    && request.target.url == self.location.url
                    && request.fragment_navigation;
                if fragment_only {
                    self.navigate_location_mode(request.target, true, request.replace);
                } else if request.reload && self.current_request.is_post() {
                    self.ask_resubmission(
                        request.target,
                        self.current_request.clone(),
                        NavigationKind::Reload { viewport: self.scroll, mode: self.history_controls().scroll_restoration() },
                        crate::http::FetchMode::Normal,
                    );
                    return true;
                } else {
                    let kind = if request.reload {
                        NavigationKind::Reload { viewport: self.scroll, mode: self.history_controls().scroll_restoration() }
                    } else if request.replace {
                        NavigationKind::ScriptReplace(None)
                    } else {
                        NavigationKind::ScriptNew
                    };
                    self.start_network_request_with_policy(
                        request.target,
                        kind,
                        crate::http::FetchMode::Normal,
                        request.request,
                        request.form_policy,
                    );
                    return true;
                }
            }
        }
        if let Some(delta) = history_delta {
            if self.admit_script_navigation() {
                if self.native_page_active() {
                    self.queue_native_script_history(delta);
                } else if delta == 0 {
                    self.reload_request(crate::http::FetchMode::Normal);
                    return true;
                } else if let Some(selection) = self.history_controls().select(delta as isize) {
                    self.apply_history_traversal(selection);
                    if self.script_jobs_paused() { return true; }
                    changed = true;
                }
            }
        }
        if let Some(fonts) = fonts {
            self.follow_font_plan(Some(&fonts));
            self.request_late_fonts();
        }
        if let Some(order) = native { self.submit_page_network_request(order); }
        if let Some((removed, requests)) = stylesheets { self.admit_stylesheet_requests(removed, requests); }
        if let Some((changed, removed, requests)) = images { self.admit_image_requests(changed, removed, requests); }
        if let Some(generation) = fetch_body_read {
            // The page asks again when the window does not get to it now.
            if history_delta.is_none() && !self.script_jobs_paused() {
                if let Some(page_key) = self.native_page_key() {
                    changed |= self.queue_native_completion(super::page_worker::Command::FetchBodyReadResult(page_key, generation));
                }
            }
        }
        if self.native_page_active() {
            self.admit_native_scripts(requests);
        } else {
            for request in requests { self.submit_dynamic_script(request); }
        }
        changed
    }

    pub(super) fn submit_dynamic_script(&mut self, request: ScriptOrder) {
        let number = request.number;
        if self.dynamic_scripts.is_none() {
            match Worker::new(self.wake.clone(), self.trust.clone(), self.cookies.clone()) {
                Ok(worker) => self.dynamic_scripts = Some(worker),
                Err(error) => {
                    self.finish_dynamic_script(number, Err(error));
                    return;
                }
            }
        }
        let job = Job {
            epoch: self.script_epoch,
            load: self.load_network.clone().filter(|_| request.from_markup),
            request,
            blocking: Arc::new(crate::blocking::Policy::new(
                &self.profile.data().settings.blocking,
            )),
            network: self.resource_network.clone(),
            cancel: Arc::new(AtomicBool::new(false)),
            side: self.page_side,
            _storage:None,
        };
        match self.dynamic_scripts.as_ref().unwrap().submit(job) {
            Ok(()) => self.dynamic_pending += 1,
            Err(error) => self.finish_dynamic_script(number, Err(error)),
        }
    }

    pub(super) fn poll_dynamic_scripts(&mut self) -> bool {
        if self.native_page_completion_pending() { return false; }
        if self.script_jobs_paused() || self.native_page_stopped() {
            return false;
        }
        let Some(completion) = self.dynamic_scripts.as_ref().and_then(Worker::poll) else {
            return false;
        };
        if completion.epoch != self.script_epoch {
            return false;
        }
        self.dynamic_pending = self.dynamic_pending.saturating_sub(1);
        if let Some(page_key) = self.native_page_key() {
            self.events.extend(completion.events);
            return self.queue_native_completion(page_worker::Command::DynamicScript {
                page_key, number: completion.number, result: completion.result.map_err(ScriptFailure::into_message),
            });
        }
        self.events.extend(completion.events);
        self.finish_dynamic_script(completion.number, completion.result.map_err(ScriptFailure::into_message));
        true
    }

    fn finish_dynamic_script(
        &mut self,
        number: u64,
        result: Result<loader::Script, String>,
    ) {
        if let Some(page_key) = self.native_page_key() {
            self.queue_native_completion(page_worker::Command::DynamicScript {
                page_key, number, result,
            });
            return;
        }
        let Some(page) = &mut self.scripting else {
            return;
        };
        let outcome =
            page.complete_script_order(&mut self.document, &mut self.forms, number, result);
        if outcome.layout_changed {
            self.reflow();
        }
        // Finish this owned resource task before consuming its queued navigation.
        self.resume_background_loading();
        self.validate_control_focus();
        self.sync_editors();
        self.show_script_errors();
        if self.view == View::Resources {
            self.refresh_resource_view();
        }
    }
}
