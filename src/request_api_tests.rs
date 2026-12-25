use super::*;

#[derive(Default)]
struct RequestHost {
    created: Vec<(u32, Option<u32>)>,
    refuse_signal: bool,
}

impl Host for RequestHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> {
        Err("Unexpected native property access".into())
    }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> {
        Err("Unexpected native property write".into())
    }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> {
        Err("Unexpected native function call".into())
    }
    fn validate_fetch_request_owner(&self, owner: u32) -> Result<(), String> {
        if owner == 9 {
            Ok(())
        } else {
            Err("Unknown Request owner".into())
        }
    }
    fn fetch_request_environment(&mut self, owner: u32) -> Result<(String, crate::url::Origin), String> {
        self.validate_fetch_request_owner(owner)?;
        Ok((
            "https://base.invalid/dir/file".into(),
            crate::url::Origin::tuple(true, "owner.invalid", 443),
        ))
    }
    fn abort_signal_argument(
        &mut self,
        value: &Value,
    ) -> Result<u32, abort_interface::ArgumentError> {
        if matches!(value, Value::Host(77)) {
            Ok(77)
        } else {
            Err(abort_interface::ArgumentError::TypeError(
                "Expected test AbortSignal.".into(),
            ))
        }
    }
    fn new_dependent_signal(&mut self, owner: u32, signals: &[u32]) -> Result<u32, String> {
        self.validate_fetch_request_owner(owner)?;
        if self.refuse_signal {
            return Err("Test native AbortSignal allowance exhausted.".into());
        }
        self.created.push((owner, signals.first().copied()));
        Ok(999 + self.created.len() as u32)
    }
}

fn start() -> (Runtime, RequestHost) {
    let mut runtime = Runtime::for_test();
    runtime.bind_browser_global(9).unwrap();
    runtime
        .define_global("suppliedSignal", Value::Host(77))
        .unwrap();
    (runtime, RequestHost::default())
}

fn succeeds(source: &str, after_jobs: &str) -> RequestHost {
    let (mut runtime, mut host) = start();
    runtime.execute(source, &mut host).unwrap();
    assert!(runtime.microtask_checkpoint(&mut host).unwrap().is_empty());
    assert_eq!(
        runtime.execute(after_jobs, &mut host).unwrap().to_text(),
        "ok"
    );
    host
}

#[test]
fn fetch_request_native_state_settings_and_conversion_order() {
    let host = succeeds(
        r#"
var steps=[], input={toString:function(){steps.push('input');return '../Q?q=1#tail';}};
var init={get body(){steps.push('body');return null;},get headers(){steps.push('headers');return [['X-Q',' A ']];},
get method(){steps.push('method');return {toString:function(){steps.push('method-string');return 'pOsT';}};},
get signal(){steps.push('signal');return suppliedSignal;}, get window(){steps.push('window');return null;},
referrer:'https://owner.invalid/url',credentials:'include',keepalive:1,integrity:'\ud800'};
var r=new Request(input,init), copy=r.clone();
if(steps.join(',')!=='input,body,headers,method,method-string,signal,window')throw 'conversion order';
if(r.url!=='https://base.invalid/Q?q=1#tail'||r.method!=='POST'||r.headers.get('x-q')!=='A'||r.headers!==r.headers)throw 'URL, method, headers';
if(r.mode!=='cors'||r.redirect!=='follow'||r.cache!=='default'||r.destination!==''||r.duplex!=='half'||r.credentials!=='include'||!r.keepalive||r.isReloadNavigation||r.isHistoryNavigation||r.body!==null||r.bodyUsed)throw 'fields';
if(r.referrer!=='https://owner.invalid/url'||r.integrity!=='\ud800'||r.signal===suppliedSignal||copy.signal===r.signal)throw 'referrer, DOMString, signal';
if(copy.referrer!==r.referrer||copy.headers===r.headers||new Request(r).referrer!==r.referrer||new Request(r,{keepalive:false}).referrer!=='about:client')throw 'inheritance';
if(new Request(r,{referrer:'https://outside.invalid/'}).referrer!=='about:client'||new Request(r,{referrer:''}).referrer!=='')throw 'referrer authority';
if(Request.length!==1||Object.keys(r).length||!(r instanceof Request)||Object.prototype.toString.call(r)!=='[object Request]')throw 'shape';
"#,
        "'ok';",
    );
    assert_eq!(
        host.created[..4],
        [
            (9, Some(77)),
            (9, Some(1000)),
            (9, Some(1000)),
            (9, Some(1000))
        ]
    );
}

#[test]
fn fetch_request_guard_does_not_accept_transport_owned_or_unsafe_no_cors_headers() {
    succeeds(
        r#"
var plain=new Headers([['Cookie','pretend'],['X-test','provided']]);
var r=new Request('/check',{headers:plain}), h=r.headers;
if(h===plain||h.has('cookie')||!plain.has('cookie')||h.get('x-test')!=='provided')throw 'guarded copy';
for(var name of ['Origin','Sec-A','Proxy-A','Content-length','Set-Cookie'])h.set(name,'bad');
if(h.has('origin')||h.has('sec-a')||h.has('proxy-a')||h.has('content-length')||h.has('set-cookie'))throw 'browser-owned name';
h.set('X-HTTP-Method-Override','PATCH');h.append('X-HTTP-Method-Override','"q,q", trAce');
if(h.get('x-http-method-override')!=='PATCH')throw 'forbidden method override';
h.set('X-HTTP-Method-Override','"a,TRACE,b"');if(h.get('x-http-method-override')!=='"a,TRACE,b"')throw 'quoted syntax';
var n=new Request(r,{mode:'no-cors', method:'POST', body:'safe'}), a=n.headers;
if(a.has('x-test')||a.has('x-http-method-override')||a.get('content-type')!=='text/plain;charset=UTF-8')throw 're-guarded copy and body type';
a.set('content-type','application/json');a.set('Range','bytes=0-2');a.set('accept','a'.repeat(124));a.append('accept','bc');a.append('accept','d');
if(a.has('range')||a.get('content-type')!=='text/plain;charset=UTF-8'||a.get('accept')!=='a'.repeat(124)+', bc')throw 'post-combination safelist';
a.set('accept','\u00e9'.repeat(128));if(a.get('accept').length!==128)throw 'ByteString wire length';a.delete('accept');if(a.has('accept'))throw 'delete';
var sanitized=new Request('/type',{mode:'no-cors',method:'POST',headers:{'content-type':'application/json'},body:'plain'});
if(sanitized.headers.get('content-type')!=='text/plain;charset=UTF-8')throw 'default after guard';
"#,
        "'ok';",
    );
}

#[test]
fn fetch_request_body_clone_transfer_snapshot_and_refusal_recovery() {
    succeeds(
        r#"
var count=0, bytes=new Uint8Array([7,31,43,255]);
var r=new Request('/bytes',{method:'PATCH',body:new DataView(bytes.buffer,1,2)}), c=r.clone();
bytes[1]=99;
var moved=new Request(r);if(!r.bodyUsed||moved.bodyUsed||c.bodyUsed||moved.headers===r.headers)throw 'body transfer';
moved.bytes().then(function(out){if(out[0]!==31||out[1]!==43)throw 'snapshotted view';out[0]=5;count++;});
c.arrayBuffer().then(function(out){var copy=new Uint8Array(out);if(copy[0]!==31||copy[1]!==43)throw 'independent body clone';count++;});
r.text().catch(function(e){if(!(e instanceof TypeError))throw e;count++;});
var reset=new Request(r,{method:'POST',body:'{"x":3}'});reset.json().then(function(value){if(value.x!==3)throw 'fresh replacement body';count++;});
var empty=new Request('/empty');empty.text().then(function(out){if(out!==''||empty.bodyUsed)throw 'null body';count++;});
for(var attempt of [
function(){new Request();},function(){Request('/without-new');},function(){new Request('https://user:password@base.invalid/');},
function(){new Request('/bad',{method:'TRaCK'});},function(){new Request('/bad',{method:'bad method'});},
function(){new Request('/bad',{mode:'navigate'});},function(){new Request('/bad',{cache:'only-if-cached'});},
function(){new Request('/bad',{mode:'no-cors',method:'PATCH'});},function(){new Request('/bad',{body:''});},
function(){new Request('/bad',{window:{}});},function(){new Request('/bad',{signal:{}});},function(){r.clone();},
function(){Object.getOwnPropertyDescriptor(Request.prototype,'method').get.call(Object.create(Request.prototype));}
]){var caught=false;try{attempt();}catch(e){caught=e instanceof TypeError;}if(!caught)throw 'missing TypeError';}
if(new Request('/recovery',{method:'patch'}).method!=='patch')throw 'extension method spelling';
"#,
        "if(count!==5)throw 'queued Body results';'ok';",
    );
}

#[test]
fn fetch_request_blob_input_normalizes_inferred_type_and_applies_guards() {
    succeeds(r#"
var blob = new Blob(['source'], {type:'  TEXT/PLAIN  '}), count = 0;
blob.toString = function(){throw 'Blob must not stringify';};
var r = new Request('/data',{method:'POST',body:blob});
if (r.headers.get('content-type') !== 'text/plain') throw 'normalized type';
var override = new Request('/data',{method:'POST',body:blob,headers:{'Content-Type':'x/override'}});
if (override.headers.get('content-type') !== 'x/override') throw 'explicit type';
var restricted = new Request('/data',{method:'POST',mode:'no-cors',body:new Blob(['z'],{type:'application/json'})});
if (restricted.headers.has('content-type')) throw 'unsafe inferred type';
var empty = new Request('/empty',{method:'POST',body:new Blob()});
if (empty.body === null || empty.headers.has('content-type')) throw 'empty body and type';
var caught = false;
try { new Request('/data',{body:new Blob()}); } catch(e) { caught = e instanceof TypeError; }
if (!caught) throw 'GET accepts empty Blob';
r.text().then(function(text){ if(text !== 'source') throw 'raw source'; count++; });
new Request('/again',{method:'POST',body:blob}).text().then(function(text){
    if(text !== 'source') throw 'Blob reuse';
    count++;
});
"#, "if(count!==2)throw 'Blob requests';'ok';");
}

#[test]
fn fetch_request_body_stream_lock_disturbance_and_fifo_promises() {
    succeeds(
        r#"
var steps=[], r=new Request('/stream',{method:'POST',body:new Uint8Array([3,22,255])});
var s=r.body, rd=s.getReader();
if(s!==r.body||!s.locked||r.bodyUsed||Object.prototype.toString.call(s)!=='[object ReadableStream]')throw 'fresh stream';
var refused=0;
for(var attempt of [function(){r.clone();},function(){new Request(r);},function(){s.getReader();}]){
  try{attempt();}catch(e){if(e instanceof TypeError)refused++;}
}
if(refused!==3)throw 'expected lock refusal';
r.text().then(function(){throw 'locked body consumed';},function(e){if(!(e instanceof TypeError))throw e;steps.push('locked');});
var originalClosed=rd.closed;
originalClosed.then(function(){steps.push('closed');});
rd.read().then(function(item){if(item.done||!(item.value instanceof Uint8Array)||item.value.join(',')!=='3,22,255')throw 'chunk';steps.push('read');});
rd.read().then(function(item){if(!item.done||item.value!==undefined)throw 'EOF';steps.push('eof');});
if(!r.bodyUsed||r.body!==s)throw 'disturbed stream';
rd.releaseLock();
if(s.locked||rd.closed===originalClosed)throw 'released closed reader';
rd.closed.catch(function(e){if(!(e instanceof TypeError))throw e;steps.push('released');});
rd.read().catch(function(e){if(!(e instanceof TypeError))throw e;steps.push('unbound');});
steps.push('synchronous');
"#,
        "if(steps.join(',')!=='synchronous,locked,closed,read,eof,released,unbound')throw steps.join(',');'ok';",
    );
}

#[test]
fn fetch_buffered_byob_request_reentrant_release_and_forwarded_source_recovery() {
    succeeds(r#"
var r = new Request('/owner',{method:'POST',body:new Uint8Array([7,8,9])});
var source = r.body, forwarded = new Request(r), stream = forwarded.body;
var reader = stream.getReader({mode:'byob'}), refused = new Uint8Array(1), hits=0;
reader.read(refused, {get min(){ reader.releaseLock(); return 1; }}).catch(function(e){
    if(!(e instanceof TypeError) || refused.buffer.detached) throw 'reentrant release';
    hits++;
});
if(!source.locked || stream.locked || forwarded.bodyUsed) throw 'refused reader changed source';
var replacement = stream.getReader({mode:'byob'});
replacement.read(new Uint8Array(1)).then(function(result){
    if(result.done || result.value.join()!=='7') throw 'forwarded partial body';
    hits++;
});
if(!source.locked || !forwarded.bodyUsed) throw 'partial transfer unlocked the original';
replacement.releaseLock();
stream.getReader().read().then(function(result){
    if(result.done || result.value.join()!=='8,9') throw 'forwarded remaining body';
    hits++;
});
if(source.locked) throw 'completed transfer kept the original locked';
"#, "if(hits!==3)throw hits;'ok';");
}

#[test]
fn fetch_request_body_stream_refused_reader_preserves_slots_and_source() {
    let (mut runtime, mut host) = start();
    let stream = runtime
        .execute(
            "var bodyOwner=new Request('/read',{method:'POST',body:'x'});bodyOwner.body;",
            &mut host,
        )
        .unwrap();
    let test_entry_arenas = runtime.limits.test_entry_arenas;
    let promises = runtime.limits.capacity.promises;
    let checkpoint = (
        runtime.objects.len(),
        runtime.properties,
        runtime.value_bytes,
    );
    runtime.limits.test_entry_arenas = true;
    runtime.limits.capacity.promises = 0;
    for _ in 0..3 {
        assert!(
            runtime
                .fetch_body_stream_builtin(
                    super::super::fetch_body_stream::Op::GetReader,
                    &[],
                    stream.clone(),
                    &mut host,
                )
                .is_err()
        );
        assert_eq!(
            (
                runtime.objects.len(),
                runtime.properties,
                runtime.value_bytes
            ),
            checkpoint
        );
    }
    runtime.limits.capacity.promises = promises;
    runtime.limits.test_entry_arenas = test_entry_arenas;
    runtime.begin_job();
    let refusal = runtime
        .execute("new Response(bodyOwner.body);", &mut host)
        .unwrap_err();
    assert!(
        refusal.contains("Streaming Fetch BodyInit is not implemented"),
        "{refusal}"
    );
    runtime.begin_job();
    assert_eq!(
        runtime.execute(
            "if(bodyOwner.body.locked||bodyOwner.bodyUsed||bodyOwner.body.cancel.length!==0)throw 'refusal changed stream';bodyOwner.body.getReader();'ok';",
            &mut host,
        ).unwrap().to_text(),
        "ok",
    );
}

#[test]
fn fetch_request_body_stream_transfer_releases_upstream_locks_when_drained() {
    succeeds(
        r#"
var steps=[], original=new Request('/proxy',{method:'POST',body:'through'}), first=original.body;
var middle=new Request(original), second=middle.body;
var last=new Request(middle), twin=last.clone();
if(!first.locked||!second.locked||!original.bodyUsed||!middle.bodyUsed)throw 'proxy did not hold source locks';
twin.text().then(function(value){if(value!=='through')throw value;steps.push('twin');});
if(first.locked||second.locked||original.body!==first||middle.body!==second||last.bodyUsed)throw 'source locks not released';
last.text().then(function(value){if(value!=='through')throw value;steps.push('last');});
"#,
        "if(steps.join(',')!=='twin,last')throw steps.join(',');'ok';",
    );
}

#[test]
fn fetch_request_body_stream_does_not_publish_read_or_cancel_after_result_promise_refusal() {
    use super::super::fetch_body_stream::Op;
    let (mut runtime, mut host) = start();
    let reader = runtime.execute(
        "var r=new Request('/read',{method:'POST',body:'paid bytes'});var reader=r.body.getReader();new Uint8Array(1);reader;",
        &mut host,
    ).unwrap();
    let stream = runtime
        .execute("var c=new Response('cancel');c.body;", &mut host)
        .unwrap();
    let test_entry_arenas = runtime.limits.test_entry_arenas;
    let promises = runtime.limits.capacity.promises;
    runtime.limits.test_entry_arenas = true;
    runtime.limits.capacity.promises = 0;
    let cost = |runtime: &Runtime| {
        (
            runtime.objects.len(),
            runtime.properties,
            runtime.value_bytes,
            runtime.retained_binary,
        )
    };
    let checkpoint = cost(&runtime);
    for (operation, receiver) in [
        (Op::Read, reader.clone()),
        (Op::CancelReader, reader.clone()),
        (Op::CancelStream, stream),
    ] {
        let error = runtime
            .fetch_body_stream_builtin(operation, &[], receiver, &mut host)
            .unwrap_err();
        assert!(error.display().contains("Promise identity limit reached"));
        assert_eq!(cost(&runtime), checkpoint);
    }
    runtime.limits.capacity.promises = promises;
    runtime.limits.test_entry_arenas = test_entry_arenas;
    // Leave space for the result root, but not for its unpublished Promise.
    let budget = runtime.limits.heap.retained_values;
    runtime.limits.heap.retained_values = runtime.value_bytes.saturating_add(256 * 1024);
    let roots = runtime.root_marker();
    let mut one_slot = roots;
    loop {
        let before = runtime.root_marker();
        if runtime.push_transient_value(&reader).is_err() {
            break;
        }
        one_slot = before;
    }
    runtime.restore_root_marker(one_slot);
    let error = runtime
        .fetch_body_stream_builtin(Op::Read, &[], reader, &mut host)
        .unwrap_err();
    assert!(error.display().contains("Transient root-reference limit reached"));
    assert_eq!(cost(&runtime), checkpoint);
    runtime.restore_root_marker(roots);
    runtime.limits.heap.retained_values = budget;
    runtime.begin_job();
    runtime.execute(
        "if(!r.body.locked||r.bodyUsed||c.bodyUsed)throw 'early disturbance';var byte=0;reader.read().then(function(x){byte=x.value[0];});",
        &mut host,
    ).unwrap();
    assert!(runtime.microtask_checkpoint(&mut host).unwrap().is_empty());
    assert_eq!(
        runtime.execute("byte;", &mut host).unwrap().to_text(),
        "112"
    );
}

#[test]
fn fetch_response_body_stream_tee_cancel_empty_and_release_pending_reader() {
    succeeds(
        r#"
var steps=[], r=new Response('snow'), old=r.body, c=r.clone();
if(!old.locked||r.body===old||c.body===r.body||c.bodyUsed||r.bodyUsed)throw 'tee branches';
var reader=r.body.getReader(), closed=reader.closed;
reader.releaseLock();
if(reader.closed!==closed||r.body.locked||r.bodyUsed)throw 'released pending reader';
closed.catch(function(e){if(!(e instanceof TypeError))throw e;steps.push('release');});
var replacement=r.body.getReader();
replacement.cancel().then(function(){steps.push('cancel');});
if(!r.bodyUsed||c.bodyUsed||!r.body.locked)throw 'independent cancel';
c.text().then(function(value){if(value!=='snow')throw value;steps.push('clone');});
var empty=new Response(''), nullBody=new Response();
if(empty.body===null||nullBody.body!==null||empty.bodyUsed)throw 'null vs empty';
empty.body.getReader().read().then(function(item){if(!item.done||item.value!==undefined||!empty.bodyUsed)throw 'empty body';steps.push('empty');});
"#,
        "if(steps.join(',')!=='release,cancel,clone,empty')throw steps.join(',');'ok';",
    );
}

#[test]
fn fetch_request_refused_construction_preserves_the_input_body_and_signal() {
    let (mut runtime, mut host) = start();
    runtime
        .execute(
            "var request=new Request('/input',{method:'POST',body:'keep'});",
            &mut host,
        )
        .unwrap();
    let source = runtime.execute("request;", &mut host).unwrap();
    let checkpoint = (
        runtime.objects.len(),
        runtime.properties,
        runtime.value_bytes,
    );
    let previous = runtime.limits.heap.retained_values;
    runtime.limits.heap.retained_values = runtime.value_bytes;
    let error = runtime
        .request_construct(std::slice::from_ref(&source), None, &mut host)
        .unwrap_err();
    let message = error.display();
    assert!(message.contains("storage allowance"), "{message}");
    assert_eq!(
        (
            runtime.objects.len(),
            runtime.properties,
            runtime.value_bytes
        ),
        checkpoint
    );
    assert_eq!(host.created.len(), 1);
    runtime.limits.heap.retained_values = previous;
    host.refuse_signal = true;
    let id = runtime.request_id(&source, &mut host).unwrap();
    for _ in 0..3 {
        let error = runtime
            .request_construct(std::slice::from_ref(&source), None, &mut host)
            .unwrap_err();
        assert!(
            error
                .display()
                .contains("Test native AbortSignal allowance")
        );
        let error = runtime.request_clone(id, &mut host).unwrap_err();
        assert!(
            error
                .display()
                .contains("Test native AbortSignal allowance")
        );
        assert_eq!(
            (
                runtime.objects.len(),
                runtime.properties,
                runtime.value_bytes
            ),
            checkpoint
        );
        assert!(
            !runtime.objects[id]
                .request
                .as_ref()
                .unwrap()
                .body
                .disturbed()
        );
        assert_eq!(host.created.len(), 1);
    }
    host.refuse_signal = false;
    runtime.begin_job();
    assert_eq!(runtime.execute("if(request.bodyUsed)throw 'early transfer';var recovered=new Request(request);if(!request.bodyUsed||recovered.bodyUsed)throw 'transfer retry';'ok';", &mut host).unwrap().to_text(), "ok");
}

#[test]
fn fetch_request_data_url_preserves_metadata_and_prepares_local_response() {
    let (mut runtime, mut host) = start();
    let value = runtime.execute(r#"
var order='', init=Object.defineProperty({method:'POST',body:'payload'}, 'duplex',
    {get:function(){order+='d';return 'half';}});
var probe=new Request({toString:function(){order+='u';return ' Da\nta:text/plain,café?q=x#part ';}},init);
var copy=probe.clone(), again=new Request(copy);
if(order!=='ud'||probe.url!=='data:text/plain,caf%C3%A9?q=x#part'||again.url!==probe.url||
   probe.method!=='POST'||probe.bodyUsed||again.bodyUsed)throw 'data URL state';
again;
"#, &mut host).unwrap();
    for (input, expected_type) in [(value, "text/plain"), (Value::String("data:,local".into()), "text/plain;charset=US-ASCII")] {
        let prepared = runtime.prepare_native_fetch(&[input], &mut host).unwrap();
        let super::request_api::PreparedFetch::Data { parsed, .. } = prepared else {
            panic!("data URL reached network dispatch");
        };
        assert_eq!(parsed.content_type, expected_type);
    }
    assert_eq!(runtime.execute("again.bodyUsed || again.body.locked;", &mut host).unwrap().to_text(), "false");
    let malformed = runtime.execute("var malformed=new Request('data:invalid',{method:'POST',body:'payload'});malformed;", &mut host).unwrap();
    let error = runtime.prepare_native_fetch(&[malformed], &mut host).err().unwrap();
    assert!(error.message.contains("comma separator"), "{}", error.message);
    assert_eq!(runtime.execute("malformed.bodyUsed || malformed.body.locked;", &mut host).unwrap().to_text(), "false");
}

#[test]
fn fetch_reload_reaches_network_with_cache_bypass_mode() {
    let (mut runtime, mut host) = start();
    let input = runtime.execute("new Request('https://youtube.com/', {cache:'reload'})", &mut host).unwrap();
    let super::request_api::PreparedFetch::Network(request, _) = runtime.prepare_native_fetch(&[input], &mut host)
        .expect("reload must reach the Fetch network coordinator")
    else { panic!("HTTP reload took a local response path"); };
    assert!(matches!(request.outgoing.method, crate::http::ScriptMethod::Get));
    assert_eq!(request.cache_mode, crate::http::FetchMode::FullReload);
    runtime.begin_job();
    let no_store = runtime.execute("new Request('/api', {cache:'no-store'})", &mut host).unwrap();
    let super::request_api::PreparedFetch::Network(request, _) = runtime.prepare_native_fetch(&[no_store], &mut host)
        .expect("no-store must reach the Fetch network coordinator")
    else { panic!("HTTP no-store took a local response path"); };
    assert_eq!(request.cache_mode, crate::http::FetchMode::NoStore);
    for options in ["{cache:'force-cache'}", "{keepalive:true}"] {
        runtime.begin_job();
        let input = runtime.execute(&format!("new Request('/api', {options})"), &mut host).unwrap();
        let error = runtime.prepare_native_fetch(&[input], &mut host).err()
            .expect("unsupported Fetch option must remain refused");
        assert!(error.message.contains("The requested Fetch options are unavailable"),
            "{options}: {}", error.message);
    }
}

#[test]
fn fetch_same_origin_post_uses_owner_origin_with_default_referrer_policy() {
    let (mut runtime, mut host) = start();
    let input = runtime.execute(r#"new Request('/api/search', {
        mode: 'same-origin', method: 'POST', body: '{}', headers: {'content-type': 'application/json'}
    })"#, &mut host).unwrap();
    let super::request_api::PreparedFetch::Network(request, _) = runtime.prepare_native_fetch(&[input], &mut host)
        .expect("same-origin POST must reach the Fetch coordinator")
    else { panic!("same-origin POST took a local response path"); };
    assert!(matches!(request.outgoing.method, crate::http::ScriptMethod::Post));
    assert!(matches!(request.origin_header, crate::http::ScriptOriginHeader::Owner));
    assert!(matches!(request.target_scope, crate::script_request_core::TargetScope::SameOrigin));
    assert!(matches!(request.referrer,
        crate::script_request_core::FetchReferrer::InheritFromDocument(_)));
}

#[test]
fn fetch_post_inherits_document_referrer_without_explicit_init_policy() {
    let (mut runtime, mut host) = start();
    let input = runtime.execute(r#"new Request('/api/search', {
        method: 'POST', body: '{}', headers: {'content-type': 'application/json'}
    })"#, &mut host).unwrap();
    let super::request_api::PreparedFetch::Network(request, _) = runtime.prepare_native_fetch(&[input], &mut host)
        .expect("ordinary same-origin POST should reach the Fetch coordinator")
    else { panic!("HTTP POST took a local response path"); };
    assert!(matches!(request.outgoing.method, crate::http::ScriptMethod::Post));
    assert!(matches!(request.origin_header, crate::http::ScriptOriginHeader::Owner));
    assert!(matches!(request.referrer,
        crate::script_request_core::FetchReferrer::InheritFromDocument(_)));
}
