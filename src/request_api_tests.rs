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
    fn fetch_request_environment(&mut self, owner: u32) -> Result<(String, String), String> {
        self.validate_fetch_request_owner(owner)?;
        Ok((
            "https://base.invalid/dir/file".into(),
            "https://owner.invalid".into(),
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
fn fetch_request_unavailable_stream_does_not_consume_buffer() {
    let (mut runtime, mut host) = start();
    let err = runtime
        .execute(
            "var r=new Request('/stream',{method:'POST',body:'payload'});r.body;",
            &mut host,
        )
        .unwrap_err();
    assert!(
        err.contains("ReadableStream access is not implemented"),
        "{err}"
    );
    assert_eq!(
        runtime.execute("r.bodyUsed;", &mut host).unwrap().to_text(),
        "false"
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
        assert!(!runtime.objects[id].request.as_ref().unwrap().used);
        assert_eq!(host.created.len(), 1);
    }
    host.refuse_signal = false;
    runtime.begin_job();
    assert_eq!(runtime.execute("if(request.bodyUsed)throw 'early transfer';var recovered=new Request(request);if(!request.bodyUsed||recovered.bodyUsed)throw 'transfer retry';'ok';", &mut host).unwrap().to_text(), "ok");
}
