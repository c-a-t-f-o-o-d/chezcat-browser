//! Original buffered Response and Body protocol checks.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> {
        Err("Response must not read native hosts".into())
    }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> {
        Err("Response must not write native hosts".into())
    }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> {
        Err("Response must not call native hosts".into())
    }
}
fn succeeds(source: &str, after: &str) {
    let mut runtime = Runtime::for_test();
    runtime.execute(source, &mut NoHost).unwrap();
    assert!(runtime
        .microtask_checkpoint(&mut NoHost)
        .unwrap()
        .is_empty());
    assert_eq!(runtime.execute(after, &mut NoHost).unwrap().to_text(), "ok");
}
#[test]
fn fetch_response_real_status_headers_readonly_slots_and_error_guard() {
    succeeds(
        r#"
var input=new Headers([['X-Native','one'],['Set-Cookie','private=authored']]),r=new Response(null,{status:201.8,statusText:'Created',headers:input});
if(r.status!==201||!r.ok||r.statusText!=='Created'||r.type!=='default'||r.url!==''||r.redirected||r.body!==null||r.bodyUsed||r.headers===input||r.headers.get('x-native')!=='one'||r.headers.has('set-cookie'))throw 'real metadata and response header guard';
r.headers.append('Set-Cookie','still=private');r.headers.set('x-native','two');if(r.headers.getSetCookie().length||input.get('x-native')!=='one'||r.headers.get('x-native')!=='two')throw 'native response headers independence';
if(Object.keys(r).length||Object.hasOwn(r,'status')||Object.prototype.toString.call(r)!=='[object Response]'||Response.length!==0||r.clone.length!==0||r.text.length!==0)throw 'native descriptors';
r.status=400;if(r.status!==201)throw 'readonly';var error=Response.error();if(error.status!==0||error.ok||error.type!=='error'||error.body!==null||error.bodyUsed)throw 'network error metadata';
var calls=0,caught=false;try{error.headers.append('x',{toString:function(){calls++;return 'v';}});}catch(e){caught=e instanceof TypeError;}if(!caught||calls!==1||error.headers.has('x'))throw 'immutable native headers';
if(new Response(null,{status:65736}).status!==200)throw 'Web IDL unsigned short';
for(var status of [0,199,600,NaN,Infinity]){caught=false;try{new Response(null,{status:status});}catch(e){caught=e instanceof RangeError;}if(!caught)throw 'status range';}
for(var status of [204,205,304]){caught=false;try{new Response('',{status:status});}catch(e){caught=e instanceof TypeError;}if(!caught)throw 'non-null empty body';}
for(var text of ['bad\r\ntext','\u007f','\u0100']){caught=false;try{new Response(null,{statusText:text});}catch(e){caught=e instanceof TypeError;}if(!caught)throw 'reason phrase bytes';}
"#,
        "'ok';",
    );
}
#[test]
fn response_error_factory_rolls_back_unpublished_headers_on_object_refusal() {
    let mut runtime = Runtime::for_test();
    let factory = runtime.execute("Response.error;", &mut NoHost).unwrap();
    runtime.ensure_global_intrinsics("Headers").unwrap();
    let objects = runtime.objects.len();
    let properties = runtime.properties;
    let retained = runtime.value_bytes;
    let limit = runtime.limits.heap.objects;
    runtime.limits.heap.objects = objects + 1;
    let error = runtime.invoke(factory.clone(), &[], Value::Undefined, &mut NoHost).unwrap_err();
    assert!(error.contains("Object identity limit"), "{error}");
    assert_eq!(runtime.objects.len(), objects);
    assert_eq!(runtime.properties, properties);
    assert_eq!(runtime.value_bytes, retained);

    runtime.limits.heap.objects = limit;
    runtime.begin_job();
    let result = runtime.invoke(factory, &[], Value::Undefined, &mut NoHost).unwrap();
    let Value::Object(id) = result else { panic!("expected a native Response"); };
    assert!(runtime.objects[id].response.is_some());
    assert_eq!(runtime.objects.len(), objects + 2);
}

#[test]
fn fetch_response_body_clone_single_use_null_body_and_intrinsic_promises() {
    succeeds(
        r#"
var r=Response.json({items:[1,2],real:true}),copy=r.clone(),count=0,OriginalPromise=Promise;
if(r.headers.get('content-type')!=='application/json'||copy.headers===r.headers)throw 'real JSON type and clone';copy.headers.set('x-copy','yes');if(r.headers.has('x-copy'))throw 'clone headers independence';
Promise=function(){throw 'replaceable global Promise must not be called';};
var promise=r.json();if(!(promise instanceof OriginalPromise)||!r.bodyUsed||copy.bodyUsed)throw 'real native Promise and use state';promise.then(function(data){if(!data.real||data.items[1]!==2)throw 'actual JSON body';count++;});
copy.text().then(function(text){if(text!=='{"items":[1,2],"real":true}')throw 'clone actual bytes';count++;});r.text().then(function(){throw 'duplicate consumption succeeded';},function(e){if(!(e instanceof TypeError))throw e;count++;});
var caught=false;try{r.clone();}catch(e){caught=e instanceof TypeError;}if(!caught)throw 'used clone';
var empty=new Response();empty.text().then(function(text){if(text!==''||empty.bodyUsed)throw 'null body consumption';count++;});empty.text().then(function(text){if(text!==''||empty.bodyUsed)throw 'repeat null body';count++;});
Response.prototype.text.call({}).catch(function(e){if(!(e instanceof TypeError))throw e;count++;});new Response('{').json().catch(function(e){if(!(e instanceof SyntaxError))throw e;count++;});
"#,
        "if(count!==7)throw 'queued results';'ok';",
    );
}
#[test]
fn fetch_response_binary_snapshot_ranges_utf8_bom_and_urlencoded_extraction_are_real() {
    succeeds(
        r#"
var source=new Uint8Array([10,65,0,255]),r=new Response(new DataView(source.buffer,1,2)),copy=r.clone(),count=0;source[1]=9;
if(r.headers.has('content-type'))throw 'binary no fabricated type';r.arrayBuffer().then(function(buffer){var bytes=new Uint8Array(buffer);if(bytes.length!==2||bytes[0]!==65||bytes[1]!==0)throw 'actual copied range';bytes[0]=99;count++;});
copy.bytes().then(function(bytes){if(!(bytes instanceof Uint8Array)||bytes[0]!==65||bytes[1]!==0)throw 'independent binary clone';count++;});
new Response(new Uint8Array([255,254,65,0])).text().then(function(text){if(text!=='\ufffd\ufffdA\0')throw 'body UTF8 never UTF16 sniff';count++;});
new Response(new Uint8Array([239,187,191,123,34,120,34,58,49,125])).json().then(function(data){if(data.x!==1)throw 'UTF8 BOM';count++;});
new Response('\ud800x').text().then(function(text){if(text!=='\ufffdx')throw 'USV replacement';count++;});
var params=new URLSearchParams({a:'before'});params.toString=function(){throw 'author serialization override';};var encoded=new Response(params,{get headers(){params.set('a','after value');return undefined;}});if(encoded.headers.get('content-type')!=='application/x-www-form-urlencoded;charset=UTF-8')throw 'native form type';encoded.text().then(function(text){if(text!=='a=after+value')throw 'extract internal post-dictionary params';count++;});
"#,
        "if(count!==6)throw 'binary results';'ok';",
    );
}
#[test]
fn fetch_response_blob_null_body_uses_guarded_mime_headers_and_fresh_results() {
    succeeds(r#"
var reads=0, first, count=0;
var originalBlob=Blob;
var response=new Response(null,{headers:[
    ['Content-Type','text/plain;CharSet=ISO-8859-1'],
    ['Content-Type','invalid, */*, Text/Plain;MeTa="A,B";meta=ignored']
]});
var fake=Blob.prototype;
Object.defineProperty(response.headers,'get',{get(){reads++;throw 'author Headers.get';}});
Blob=function(){throw 'author Blob';};
var firstPromise=response.blob();
if(!(firstPromise instanceof Promise)||response.bodyUsed)throw 'null call state';
firstPromise.then(function(blob){
    if(!(blob instanceof originalBlob)||Object.getPrototypeOf(blob)!==fake||blob.size!==0||
       blob.type!=='text/plain;meta="a,b";charset=iso-8859-1')throw 'native typed result';
    first=blob;
    count++;
});
response.headers.set('content-type','text/html;charset=utf-8, application/json');
response.blob().then(function(blob){
    if(blob===first||blob.type!=='application/json'||response.bodyUsed)throw 'fresh metadata and blob';
    count++;
});
Response.error().blob().then(function(blob){
    if(blob.size!==0||blob.type!=='')throw 'missing MIME';
    count++;
});
Response.prototype.blob.call({}).catch(function(error){
    if(!(error instanceof TypeError))throw 'genuine receiver';
    count++;
});
"#, "if(count!==4||reads)throw 'native Blob completions';'ok';");
}

#[test]
fn fetch_response_formdata_null_and_wrong_media_use_native_promises() {
    succeeds(r#"
var count=0, reads=0, NativeFormData=FormData;
var response=new Response(null,{headers:[['Content-Type','invalid, */*, Application/X-WWW-Form-Urlencoded;note="A,B"']]});
Object.defineProperty(response.headers,'get',{get(){reads++;throw 'author getter';}});
FormData=function(){throw 'author constructor';};
var promise=response.formData();
if(!(promise instanceof Promise)||response.bodyUsed||Response.prototype.formData.length!==0)throw 'null method';
promise.then(function(data){
    if(!(data instanceof NativeFormData)||Array.from(data).length||response.bodyUsed)throw 'empty native form';
    count++;
});
for(var wrong of [new Response(), new Response(null,{headers:{'Content-Type':'multipart/form-data; boundary=abc'}}), {}]){
    Response.prototype.formData.call(wrong).then(
        function(){throw 'unexpected form';},
        function(error){if(!(error instanceof TypeError))throw error;count++;}
    );
}
if (count) throw 'synchronous handlers';
"#, "if(count!==4||reads)throw 'native FormData promises';'ok';");
}

#[test]
fn fetch_response_formdata_null_refusal_does_not_retain_unpublished_promises() {
    let mut runtime = Runtime::for_test();
    let response = runtime.execute(r#"
var header={'Content-Type':'application/x-www-form-urlencoded'};
var response=new Response(null,{headers:header});
FormData;
response;
"#, &mut NoHost).unwrap();
    let limit = runtime.limits.heap.objects;
    let before = (runtime.objects.len(), runtime.properties, runtime.value_bytes);
    runtime.limits.heap.objects = before.0 + 1;
    for _ in 0..2 {
        runtime.begin_job();
        assert!(runtime.response_builtin(
            Op::ReadValue(BodyValueKind::FormData), &[], response.clone(), &mut NoHost,
        ).is_err());
        assert_eq!((runtime.objects.len(), runtime.properties, runtime.value_bytes), before);
    }
    runtime.limits.heap.objects = limit;
    runtime.execute(r#"
var recovered=false;
response.formData().then(function(data){recovered=data.entries().next().done&&!response.bodyUsed;});
"#, &mut NoHost).unwrap();
    assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
    assert_eq!(runtime.execute("recovered;", &mut NoHost).unwrap().to_text(), "true");
}

#[test]
fn fetch_response_formdata_batches_preserve_boundaries_and_check_deadline() {
    use super::super::form_data_api::FORM_PARSE_BATCH;
    let mut runtime = Runtime::for_test();
    runtime.ensure_global_intrinsics("FormData").unwrap();
    let separators = vec![b'&'; FORM_PARSE_BATCH * 2];
    let before = (runtime.objects.len(), runtime.value_bytes);
    runtime.job_deadline = std::time::Instant::now();
    assert!(runtime.form_data_from_urlencoded(&separators).unwrap_err().display().contains("Execution time"));
    assert_eq!((runtime.objects.len(), runtime.value_bytes), before);
    assert!(runtime.decode_form_utf8(b"first").unwrap_err().display().contains("Execution time"));

    runtime.begin_job();
    let name = "k".repeat(FORM_PARSE_BATCH - 1);
    let prefix = "v".repeat(FORM_PARSE_BATCH - 1);
    let input = format!("{name}={prefix}%C3%A9&second=%2B");
    let form = runtime.form_data_from_urlencoded(input.as_bytes()).unwrap();
    runtime.define_global("received", form).unwrap();
    assert_eq!(runtime.execute(
        "var path=received.keys().next().value;path.length===4095&&received.get(path).endsWith('é')&&received.get('second')==='+';",
        &mut NoHost,
    ).unwrap().to_text(), "true");
}

#[test]
fn fetch_response_multipart_formdata_rolls_back_staged_entries_and_checks_deadline() {
    let mut runtime = Runtime::for_test();
    let Value::Object(response) = runtime.execute(r#"
        FormData; File;
        new Response(null,{headers:{'Content-Type':'multipart/form-data; boundary=x'}});
    "#, &mut NoHost).unwrap() else { unreachable!() };
    let headers = runtime.objects[response].response.as_ref().unwrap().headers;
    let before = (runtime.objects.len(), runtime.properties, runtime.value_bytes, runtime.retained_binary);
    let body = b"--x\r\nContent-Disposition: form-data; name=first\r\n\r\nstaged\r\n\
        --x\r\nContent-Disposition: form-data; name=later; NAME=duplicate\r\n\r\nrefuse\r\n--x--";
    let error = runtime.create_rooted_body_value(None, body, headers, BodyValueKind::FormData, &mut NoHost)
        .unwrap_err();
    assert!(error.display().contains("Malformed multipart"));
    assert_eq!((runtime.objects.len(), runtime.properties, runtime.value_bytes, runtime.retained_binary), before);

    runtime.job_deadline = std::time::Instant::now();
    let many = vec![b'a'; super::super::form_data_api::FORM_PARSE_BATCH * 2];
    let error = runtime.create_rooted_body_value(None, &many, headers, BodyValueKind::FormData, &mut NoHost)
        .unwrap_err();
    assert!(error.display().contains("Execution time"));
    assert_eq!((runtime.objects.len(), runtime.properties, runtime.value_bytes, runtime.retained_binary), before);

    runtime.begin_job();
    runtime.create_rooted_body_value(None, b"--x--", headers, BodyValueKind::FormData, &mut NoHost).unwrap();
}

#[test]
fn fetch_response_formdata_late_decode_refusal_releases_staging_and_body() {
    let mut runtime = Runtime::for_test();
    runtime.execute(r#"
var called=0;
var content={'Content-Type':'application/x-www-form-urlencoded'};
var response=new Response('first=one&late='+'%ff'.repeat(200),{headers:content});
response.formData().then(function(){called++;},function(){called++;});
"#, &mut NoHost).unwrap();
    let ticket = runtime.next_fetch_body_read().unwrap();
    let limit = runtime.limits.capacity.string_bytes;
    let before = (runtime.objects.len(), runtime.properties, runtime.value_bytes);
    runtime.limits.capacity.string_bytes = 128;
    runtime.begin_job();
    assert!(runtime.complete_fetch_body_read(ticket, &mut NoHost).unwrap_err().contains("String limit"));
    assert!(runtime.invocation_failed_fatally());
    assert!(runtime.next_fetch_body_read().is_none());
    assert_eq!((runtime.objects.len(), runtime.properties), (before.0, before.1));
    assert!(runtime.value_bytes <= before.2 - 600);

    runtime.limits.capacity.string_bytes = limit;
    runtime.execute(r#"
if(called||!response.bodyUsed)throw 'late refusal';
new Response('ok=yes',{headers:content}).formData().then(function(result){
    if(result.get('ok')!=='yes')throw 'recovery result';called++;
});
"#, &mut NoHost).unwrap();
    let next = runtime.next_fetch_body_read().unwrap();
    assert_ne!(ticket, next);
    runtime.begin_job();
    runtime.complete_fetch_body_read(next, &mut NoHost).unwrap();
    assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
    assert_eq!(runtime.execute("called;", &mut NoHost).unwrap().to_text(), "1");
}

#[test]
fn fetch_body_read_fatal_storage_refusal_does_not_run_author_jobs_and_releases_backing() {
    let mut runtime = Runtime::for_test();
    runtime.execute(r#"
var callbacks=0;
var response=new Response('a'.repeat(4096));
response.blob().then(function(){callbacks++;},function(){callbacks++;});
"#, &mut NoHost).unwrap();
    let ticket = runtime.next_fetch_body_read().unwrap();
    let limit = runtime.limits.heap.retained_values;
    let used = runtime.value_bytes;
    runtime.limits.heap.retained_values = used;
    runtime.begin_job();
    assert!(runtime.complete_fetch_body_read(ticket, &mut NoHost).unwrap_err()
        .contains("retained storage"));
    assert!(runtime.invocation_failed_fatally());
    assert!(runtime.next_fetch_body_read().is_none());
    assert!(runtime.value_bytes <= used - 4096, "the consumed backing is no longer retained");
    assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());

    runtime.limits.heap.retained_values = limit;
    runtime.execute(r#"
if(callbacks!==0||!response.bodyUsed) throw 'fatal reaction or lost read state';
new Response('recover').blob().then(function(blob){
    if(blob.size!==7) throw 'recovered result';
    callbacks++;
});
"#, &mut NoHost).unwrap();
    let next = runtime.next_fetch_body_read().unwrap();
    assert_ne!(ticket, next);
    runtime.begin_job();
    runtime.complete_fetch_body_read(next, &mut NoHost).unwrap();
    assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
    assert_eq!(runtime.execute("callbacks;", &mut NoHost).unwrap().to_text(), "1");
}

#[test]
fn fetch_response_blob_input_uses_immutable_bytes_and_internal_media_type() {
    succeeds(r#"
var bytes = new Uint8Array([10, 65, 0, 255, 30]), resolved = 0;
var blob = new Blob([new DataView(bytes.buffer, 1, 3)], {type:'  TEXT/X-BLOB  '});
bytes[1] = 99;
Object.defineProperty(blob,'type',{get(){throw 'author type';}});
Object.defineProperty(blob,'size',{get(){throw 'author size';}});
blob.toString = function(){throw 'author string conversion';};
var r = new Response(blob), copy = r.clone();
if (r.headers.get('content-type') !== '  text/x-blob  ') throw 'internal type';
if (new Response(blob,{headers:{'Content-Type':'text/override'}}).headers.get('content-type') !== 'text/override') throw 'explicit type';
var empty = new Response(new Blob());
if (empty.headers.has('content-type') || empty.body === null) throw 'empty Blob has a body';
var caught = false;
try { new Response(new Blob(),{status:204}); } catch(e) { caught = e instanceof TypeError; }
if (!caught) throw 'null-body status accepts empty Blob';
r.bytes().then(function(out){
    if(out.length !== 3 || out[0] !== 65 || out[1] !== 0 || out[2] !== 255) throw 'raw bytes';
    out[0] = 4;
    resolved++;
});
copy.bytes().then(function(out){ if(out[0] !== 65) throw 'clone bytes'; resolved++; });
var fake = Object.create(Blob.prototype);
fake.toString = function(){return 'author text';};
new Response(fake).text().then(function(text){ if(text !== 'author text') throw 'false brand'; resolved++; });
"#, "if(resolved!==3)throw 'Blob body results';'ok';");
}

#[test]
fn fetch_response_blob_input_refuses_combined_storage_without_publishing() {
    let mut runtime = Runtime::for_test();
    let blob = runtime.execute(
        "new Blob(['a'.repeat(256)],{type:'x'.repeat(128)});", &mut NoHost,
    ).unwrap();
    let Value::Object(id) = blob else { panic!("missing Blob"); };
    let objects = runtime.objects.len();
    let used = runtime.value_bytes;
    let limit = runtime.limits.heap.retained_values;
    runtime.limits.heap.retained_values = used + 384;
    let failure = runtime.fetch_body_extract(Input::Blob(id), &mut NoHost).err().unwrap();
    assert!(failure.display().contains("Fetch body retained storage"));
    assert_eq!((runtime.objects.len(), runtime.value_bytes), (objects, used));
    runtime.limits.heap.retained_values = limit;
    runtime.begin_job();
    let (backing, content_type, _) = runtime.fetch_body_extract(Input::Blob(id), &mut NoHost).unwrap();
    assert_eq!(backing.unwrap().as_slice(), &[b'a'; 256]);
    assert_eq!(content_type.as_deref(), Some("x".repeat(128).as_str()));
}

#[test]
fn fetch_response_blob_copy_refusal_does_not_disable_lazy_headers() {
    let mut runtime = Runtime::for_test();
    runtime.ensure_global_intrinsics("Response").unwrap();
    let blob = runtime.execute("new Blob(['a'.repeat(4096)]);", &mut NoHost).unwrap();
    let limit = runtime.limits.heap.retained_values;
    let body_storage = 4096 + std::mem::size_of::<Vec<u8>>() + 2 * std::mem::size_of::<usize>();
    runtime.limits.heap.retained_values = runtime.value_bytes + body_storage;
    let failure = runtime.response_construct(&[blob], None, &mut NoHost).unwrap_err();
    assert!(failure.display().contains("Fetch body retained storage"));
    runtime.limits.heap.retained_values = limit;
    runtime.begin_job();
    assert_eq!(runtime.execute("new Response(new Blob(['ok'])).status;", &mut NoHost)
        .unwrap().to_number(), 200.0);
}

#[test]
fn fetch_response_idl_conversion_precedes_validation_and_buffer_extraction() {
    succeeds(
        r#"
var order='',body={toString:function(){order+='b';return 'body';}},r=new Response(body,{get headers(){order+='h';return {'X-Value':{toString:function(){order+='i';return 'value';}}};},get status(){order+='s';return {valueOf:function(){order+='n';return 200;}};},get statusText(){order+='t';return {toString:function(){order+='v';return 'OK';}};}});
if(order!=='bhisntv'||r.headers.get('x-value')!=='value')throw 'IDL conversion order';
var late=0,caught=false;try{new Response('x',{headers:[['bad name','v']],get statusText(){late++;return 'OK';}});}catch(e){caught=e instanceof TypeError;}if(!caught||late!==1)throw 'whole dictionary before header validation';
var source=new Uint8Array([1,2]),count=0,r=new Response(source,{get status(){source[0]=9;return 200;}});r.bytes().then(function(bytes){if(bytes[0]!==9)throw 'extract BufferSource after dictionary';count++;});
"#,
        "if(count!==1)throw 'buffer extraction result';'ok';",
    );
}
#[test]
fn fetch_response_body_promises_use_real_thenable_resolution_and_queued_jobs() {
    succeeds(r#"
var gets=0,jobs=0,result='';Object.defineProperty(Object.prototype,'then',{configurable:true,get:function(){gets++;return function(resolve){jobs++;resolve('assimilated');};}});
var promise=new Response('{"real":true}').json();if(gets!==1||jobs!==0)throw 'synchronous then getter, queued invocation';promise.then(function(value){result=value;});
"#,"delete Object.prototype.then;if(gets!==1||jobs!==1||result!=='assimilated')throw 'native resolution';'ok';");
}
#[test]
fn fetch_response_body_stream_remains_locked_after_buffered_consumption() {
    succeeds(
        r#"
var hits=0,r=new Response('real body'),stream=r.body;
if(stream===null||r.bodyUsed||stream.locked)throw 'fresh stream';
r.text().then(function(value){if(value!=='real body')throw value;hits++;});
if(!r.bodyUsed||r.body!==stream||!stream.locked)throw 'disturbed and internally locked';
var refused=false;try{stream.getReader();}catch(err){refused=err instanceof TypeError;}
if(!refused)throw 'second reader admitted';
stream.cancel().then(function(){throw 'locked cancel';},function(error){if(!(error instanceof TypeError))throw error;hits++;});
"#,
        "if(hits!==2)throw 'locked stream promises';'ok';",
    );
}

#[test]
fn fetch_buffered_byob_response_preserves_clone_and_default_reader_continuation() {
    succeeds(r#"
var response = new Response(new Uint8Array([11,12,13,14,15]));
var clone = response.clone(), stream = response.body, seen = [];
var reader = stream.getReader({mode:'byob'}), backing = new ArrayBuffer(8);
new Uint8Array(backing)[0] = 91;
if (response.bodyUsed || !stream.locked) throw 'reader lock changed bodyUsed';
reader.closed.catch(function(error) { if (!(error instanceof TypeError)) throw error; seen.push('release'); });
reader.read(new Uint16Array(backing,2,2), {min:2}).then(function(result) {
    if (result.done || result.value.length !== 2 || result.value.byteOffset !== 2 ||
        new Uint8Array(result.value.buffer).join() !== '91,0,11,12,13,14,0,0') throw 'transferred range';
    seen.push('partial');
});
if (!backing.detached || !response.bodyUsed || clone.bodyUsed) throw 'transfer or disturbance';
reader.releaseLock();
var refused = new Uint8Array(1);
reader.read(refused).catch(function(error) {
    if (!(error instanceof TypeError) || refused.buffer.detached) throw 'released reader transfer';
    seen.push('unbound');
});
var fallback = stream.getReader();
fallback.closed.then(function(){ seen.push('closed'); });
fallback.read().then(function(result) {
    if (result.done || result.value.join() !== '15') throw 'remaining byte';
    seen.push('tail');
});
clone.arrayBuffer().then(function(result){
    if (new Uint8Array(result).join() !== '11,12,13,14,15') throw 'clone cursor';
    seen.push('clone');
});
"#, "if(seen.join()!=='partial,release,unbound,closed,tail,clone')throw seen.join();'ok';");
}

#[test]
fn fetch_buffered_byob_response_eof_and_view_error_share_closed_state() {
    succeeds(r#"
var reader = new Response(new Uint8Array([6,7])).body.getReader({mode:'byob'}), hits=0;
reader.read(new DataView(new ArrayBuffer(8),2,4), {min:3}).then(function(result) {
    if (!result.done || !(result.value instanceof DataView) || result.value.byteLength !== 2 ||
        result.value.byteOffset !== 2 || result.value.getUint8(1) !== 7) throw 'aligned EOF';
    hits++;
});
var last = new ArrayBuffer(9);
reader.read(new Uint8Array(last,4,2)).then(function(result) {
    if (!result.done || result.value.byteLength !== 0 || result.value.byteOffset !== 4 ||
        result.value.buffer.byteLength !== 9) throw 'closed stream view';
    hits++;
});
if (!last.detached) throw 'closed stream did not transfer';
var response = new Response(new Uint8Array([1,2,3])), copy = response.clone(), stream = response.body;
var broken = stream.getReader({mode:'byob'}), error;
broken.closed.catch(function(reason) { if (!(reason instanceof TypeError)) throw reason; error=reason; hits++; });
var input = new Uint16Array(2);
broken.read(input, {min:2}).catch(function(reason) {
    if (reason!==error || !input.buffer.detached) throw 'alignment error identity';
    hits++;
});
if (!response.bodyUsed || copy.bodyUsed) throw 'failed stream disturbance';
broken.releaseLock();
var stillAttached = new Uint8Array(1), replacement = stream.getReader({mode:'byob'});
replacement.read(stillAttached).catch(function(reason) {
    if (reason!==error || stillAttached.buffer.detached) throw 'errored stream detached';
    hits++;
});
copy.arrayBuffer().then(function(result){
    if(new Uint8Array(result).join() !== '1,2,3') throw 'failed branch changed clone';
    hits++;
});
"#, "if(hits!==6)throw hits;'ok';");
}

#[test]
fn fetch_buffered_byob_result_allocation_refusal_refunds_transfer_and_keeps_source() {
    use super::super::fetch_body_stream::Op as StreamOp;

    let mut runtime = Runtime::for_test();
    runtime.execute(r#"
        var response = new Response('xyz');
        var reader = response.body.getReader({mode:'byob'});
        var input = new Uint8Array(8);
    "#, &mut NoHost).unwrap();
    let reader = runtime.binding_value(runtime.global_environment, "reader").unwrap();
    let input = runtime.binding_value(runtime.global_environment, "input").unwrap();
    let charged = runtime.retained_binary;
    let limit = runtime.limits.heap.objects;
    // Admit the promise, then refuse the first result object after transfer.
    runtime.limits.heap.objects = runtime.objects.len() + 1;
    let refusal = runtime.fetch_body_stream_builtin(StreamOp::ReadInto, &[input], reader, &mut NoHost).unwrap_err();
    runtime.limits.heap.objects = limit;
    assert!(refusal.exception.is_none());
    assert_eq!(runtime.retained_binary, charged - 8);

    runtime.execute(r#"
        if (!input.buffer.detached || response.bodyUsed) throw 'refusal changed the source';
        var recovered = false;
        reader.read(new Uint8Array(3)).then(function(result){
            recovered = !result.done && result.value.join() === '120,121,122';
        });
    "#, &mut NoHost).unwrap();
    assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
    assert_eq!(runtime.execute("recovered;", &mut NoHost).unwrap().to_text(), "true");
}

#[test]
fn fetch_response_resource_refusal_is_fatal_and_never_a_successful_or_rejected_promise() {
    let mut runtime = Runtime::for_test();
    runtime
        .execute("var r=new Response(new Uint8Array(4096));", &mut NoHost)
        .unwrap();
    let Value::Object(id) = runtime
        .binding_value(runtime.global_environment, "r")
        .unwrap()
    else {
        panic!()
    };
    let promises = runtime
        .objects
        .iter()
        .filter(|o| o.promise.is_some())
        .count();
    let limit = runtime.limits.heap.retained_values;
    runtime.limits.heap.retained_values = runtime.value_bytes + 16;
    let fault = runtime
        .response_builtin(
            Op::Consume("arrayBuffer"),
            &[],
            Value::Object(id),
            &mut NoHost,
        )
        .unwrap_err();
    assert!(fault.exception.is_none());
    assert_eq!(
        runtime
            .objects
            .iter()
            .filter(|o| o.promise.is_some())
            .count(),
        promises
    );
    runtime.limits.heap.retained_values = limit;
    assert_eq!(runtime.execute("if(!r.bodyUsed||r.status!==200)throw 'real failed consumption state';new Response('new job').text().then(function(text){if(text!=='new job')throw 'recovery';});'ok';",&mut NoHost).unwrap().to_text(),"ok");
    assert!(runtime
        .microtask_checkpoint(&mut NoHost)
        .unwrap()
        .is_empty());
}
