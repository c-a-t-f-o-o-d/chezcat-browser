use super::*;

struct NoHost;

impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { Err("No host read".into()) }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { Err("No host write".into()) }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { Err("No host call".into()) }
    fn date_now(&mut self) -> Result<f64, String> { Ok(1_700_000_000_123.0) }
}

#[test]
fn blob_byob_close_refusal_refunds_active_and_sibling_transfers() {
    let mut runtime = Runtime::for_capacity_test();
    runtime.execute(r#"
        var reader = new Blob(['x']).stream().getReader({mode: 'byob'});
        var published = false;
        reader.closed.then(function() {});
        reader.read(new Uint8Array(8)).then(function() { published = true; });
        reader.read(new Uint8Array(16));
    "#, &mut NoHost).unwrap();
    let charged = runtime.retained_binary;
    let ticket = runtime.next_fetch_body_read().unwrap();
    let limit = runtime.limits.capacity.promises;
    runtime.limits.capacity.promises = 0;
    let refusal = runtime.complete_fetch_body_read(ticket, &mut NoHost).unwrap_err();
    runtime.limits.capacity.promises = limit;
    assert!(refusal.contains("Microtask queue limit"), "{refusal}");
    assert_eq!(runtime.retained_binary, charged - 24);
    assert!(runtime.next_fetch_body_read().is_none());
    runtime.complete_fetch_body_read(ticket, &mut NoHost).unwrap();
    assert_eq!(runtime.retained_binary, charged - 24);
    assert_eq!(runtime.execute("published;", &mut NoHost).unwrap().to_text(), "false");
}

#[test]
fn blob_byob_result_seen_by_then_getter_keeps_storage_on_reaction_refusal() {
    let mut runtime = Runtime::for_capacity_test();
    runtime.execute(r#"
        var reader = new Blob(['x']).stream().getReader({mode: 'byob'});
        var seen;
        reader.read(new Uint8Array(8)).then(function() {});
        Object.defineProperty(Object.prototype, 'then', {configurable: true, get: function() {
            seen = this;
        }});
    "#, &mut NoHost).unwrap();
    let charged = runtime.retained_binary;
    let ticket = runtime.next_fetch_body_read().unwrap();
    let limit = runtime.limits.capacity.promises;
    runtime.limits.capacity.promises = 0;
    let refusal = runtime.complete_fetch_body_read(ticket, &mut NoHost).unwrap_err();
    runtime.limits.capacity.promises = limit;
    assert!(refusal.contains("Microtask queue limit"), "{refusal}");
    assert_eq!(runtime.retained_binary, charged);
    let checked = runtime.execute(r#"
        delete Object.prototype.then;
        !seen.done && seen.value[0] === 120 && seen.value.buffer.byteLength === 8;
    "#, &mut NoHost).unwrap();
    assert_eq!(checked.to_text(), "true");
}

#[test]
fn blob_construction_copies_view_ranges_and_normalizes_only_text_parts() {
    let mut runtime = Runtime::for_test();
    let blob = runtime.execute(r#"
var backing = new Uint8Array([11, 13, 10, 22]);
var nested = new Blob(['Z\r'], {type:'text/ignore'});
var blob = new Blob(['β\r\n\n\r\uD800', new DataView(backing.buffer,1,2), nested], {
    endings:'native', type:'TEXT/PLAIN; CHARSET=UTF-8'
});
backing[1] = 99;
if (blob.type !== 'text/plain; charset=utf-8' || Object.keys(blob).length !== 0) throw 'metadata';
if (new Blob().size !== 0 || new Blob([nested]).type !== '') throw 'defaults';
if (new Blob([], {type:'invalid\u007f'}).type !== '' || new Blob([], {type:'β'}).type !== '') throw 'invalid type';
if (Blob.length !== 0 || Blob.prototype.slice.length !== 0) throw 'arity';
if (Object.prototype.toString.call(blob) !== '[object Blob]') throw 'brand tag';
blob;
"#, &mut NoHost).unwrap();
    let Value::Object(id) = blob else { panic!("no Blob result"); };
    let data = runtime.objects[id].blob.as_ref().unwrap();
    let lines = if cfg!(windows) { "\r\n\r\n\r\n" } else { "\n\n\n" };
    assert_eq!(data.bytes, format!("β{lines}�\r\nZ\r").as_bytes());
}

#[test]
fn blob_slice_clamps_ranges_and_requires_its_genuine_receiver() {
    let mut runtime = Runtime::for_test();
    let blob = runtime.execute(r#"
var blob = new Blob(['abcdef'], {type:'text/plain'});
if (blob.size !== 6 || blob.slice().size !== 6 || blob.slice().type !== '') throw 'defaults';
if (blob.slice(3, 1).size !== 0 || blob.slice(Infinity).size !== 0 ||
    blob.slice(-Infinity).size !== 6 || blob.slice(0, NaN).size !== 0 ||
    blob.slice(-3).size !== 3) throw 'range';
var kind = Object.getOwnPropertyDescriptor(Blob.prototype, 'type');
if (!kind.enumerable || !kind.configurable || kind.set !== undefined) throw 'descriptor';
var rejection = 0, reads = 0;
try { Blob(); } catch(e) { if (e instanceof TypeError) rejection++; }
try { kind.get.call(Object.create(Blob.prototype)); } catch(e) { if (e instanceof TypeError) rejection++; }
try { Blob.prototype.slice.call({}, {valueOf(){ reads++; }}); } catch(e) { if (e instanceof TypeError) rejection++; }
if (rejection !== 3 || reads) throw 'receiver';
function Derived() {}
Derived.prototype = Object.create(Blob.prototype);
var derived = Reflect.construct(Blob, [['x']], Derived);
if (!(derived instanceof Derived) || !(derived instanceof Blob) || derived.size !== 1) throw 'newTarget';
blob.slice({valueOf(){return 1.5;}}, -1, 'TEXT/X-TEST');
"#, &mut NoHost).unwrap();
    let Value::Object(id) = blob else { panic!("no Blob result"); };
    let data = runtime.objects[id].blob.as_ref().unwrap();
    assert_eq!(data.bytes, b"cde");
    assert_eq!(data.media_type, "text/x-test");
}

#[test]
fn blob_binding_orders_iterable_and_dictionary_conversion_and_closes_on_abrupt_part() {
    let mut runtime = Runtime::for_test();
    assert_eq!(runtime.execute(r#"
var trace = '', marker = {};
var source = {[Symbol.iterator]() {
    trace += 'i';
    var yielded = false;
    return {
        next() {
            trace += 'n';
            if (yielded) return {done:true};
            yielded = true;
            return {done:false,value:{toString(){trace+='p'; return 'a';}}};
        }
    };
}};
var result = new Blob(source, {get endings(){trace+='e';return 'transparent';}, get type(){trace+='t';return 'TEST/X';}});
if (trace !== 'inpnet' || result.size !== 1 || result.type !== 'test/x') throw trace;
var closed = 0, caught = 0;
var invalid = {[Symbol.iterator]() {
    var first = true;
    return {next(){
        if (first) { first = false; return {done:false,value:'staged'}; }
        return {done:false,value:{toString(){throw marker;}}};
    },
        return(){closed++;return {};}};
}};
try { new Blob(invalid); } catch(e) { if(e===marker) caught++; }
try { new Blob('not a sequence object'); } catch(e) { if(e instanceof TypeError) caught++; }
try { new Blob([], {endings:'other'}); } catch(e) { if(e instanceof TypeError) caught++; }
if (closed !== 1 || caught !== 3) throw 'abrupt behavior';
'blob-conversion-ok';
"#, &mut NoHost).unwrap().to_text(), "blob-conversion-ok");
}

#[test]
fn blob_reads_new_target_prototype_before_capturing_binary_bytes() {
    let mut runtime = Runtime::for_test();
    let blob = runtime.execute(r#"
var bytes = new Uint8Array([11]);
var trace = '';
function Target() {}
var bound = Target.bind(null);
Object.defineProperty(bound, 'prototype', {
    get() { trace += 'p'; bytes[0] = 77; return Blob.prototype; }
});
var blob = Reflect.construct(Blob, [[bytes], {get type(){trace += 't';return 'TEST/X';}}], bound);
if (trace !== 'tp' || !(blob instanceof Blob)) throw 'construction order';
blob;
"#, &mut NoHost).unwrap();
    let Value::Object(id) = blob else { panic!("no Blob result"); };
    assert_eq!(runtime.objects[id].blob.as_ref().unwrap().bytes, [77]);
}

#[test]
fn blob_storage_refusal_does_not_publish_bytes_and_a_fresh_job_recovers() {
    let mut runtime = Runtime::for_test();
    runtime.ensure_global_intrinsics("Blob").unwrap();
    let previous_limit = runtime.limits.heap.retained_values;
    let bytes_before = runtime.value_bytes;
    let objects_before = runtime.objects.len();
    runtime.limits.heap.retained_values = bytes_before + 8;
    let failure = runtime.blob_construct(blob_api::Op::Constructor, &[], None, &mut NoHost).unwrap_err();
    assert!(failure.display().contains("Blob retained storage"));
    assert_eq!(runtime.value_bytes, bytes_before);
    assert_eq!(runtime.objects.len(), objects_before);
    runtime.limits.heap.retained_values = previous_limit;
    runtime.begin_job();
    assert_eq!(runtime.execute("new Blob(['ok']).size;", &mut NoHost).unwrap().to_number(), 2.0);
}

#[test]
fn blob_realms_keep_independent_prototypes_and_accept_genuine_foreign_parts() {
    let mut runtime = Runtime::for_capacity_test();
    let realm = runtime.allocate_intrinsic_realm().unwrap();
    let (foreign, constructor, target) = runtime.with_intrinsic_realm(Some(realm), |runtime| {
        let foreign = runtime.execute("new Blob(['realm bytes']);", &mut NoHost).unwrap();
        let constructor = runtime.execute("Blob;", &mut NoHost).unwrap();
        let target = runtime.execute("function Target() {} Target.prototype = 3; Target;", &mut NoHost).unwrap();
        Ok((foreign, constructor, target))
    }).unwrap();
    runtime.define_global("foreignBlob", foreign).unwrap();
    runtime.define_global("ForeignBlob", constructor).unwrap();
    runtime.define_global("ForeignTarget", target).unwrap();
    let result = runtime.execute(r#"
if (!(foreignBlob instanceof ForeignBlob) || foreignBlob instanceof Blob ||
    Object.getPrototypeOf(foreignBlob) !== ForeignBlob.prototype) throw 'realm prototype';
var getter = Object.getOwnPropertyDescriptor(Blob.prototype, 'size').get;
if (getter.call(foreignBlob) !== 11) throw 'genuine cross-realm receiver';
var copied = new Blob([foreignBlob]);
if (!(copied instanceof Blob) || copied instanceof ForeignBlob) throw 'producer realm';
var fallback = Reflect.construct(Blob, [['x']], ForeignTarget);
if (Object.getPrototypeOf(fallback) !== ForeignBlob.prototype) throw 'foreign target fallback';
copied;
"#, &mut NoHost).unwrap();
    let Value::Object(id) = result else { panic!("no Blob result"); };
    assert_eq!(runtime.objects[id].blob.as_ref().unwrap().bytes, b"realm bytes");
}


#[test]
fn file_construction_preserves_name_timestamp_and_blob_snapshot() {
    let mut runtime = Runtime::for_test();
    let file = runtime.execute(r#"
var NativeBlob = Blob;
Blob = function Replacement() {};
if (Object.getPrototypeOf(File) !== NativeBlob ||
    Object.getPrototypeOf(File.prototype) !== NativeBlob.prototype || File.length !== 2) throw 'inheritance';
var bytes = new Uint8Array([4, 5]);
var file = new File([new NativeBlob(['A']), bytes, 'β'], 'C:/missing/name\uD800', {
    type:'TEXT/PLAIN', lastModified:-1.75
});
bytes[0] = 99;
if (!(file instanceof File) || !(file instanceof NativeBlob) || file.size !== 5 ||
    file.type !== 'text/plain' || file.lastModified !== -1 ||
    file.name !== 'C:/missing/name\uFFFD' ||
    Object.prototype.toString.call(file) !== '[object File]') throw 'file metadata';
var sliced = file.slice(1, 3);
if (!(sliced instanceof NativeBlob) || sliced instanceof File || sliced.size !== 2) throw 'slice';
if (new File([file], undefined).name !== 'undefined' ||
    new File([], 'clock').lastModified !== 1700000000123 ||
    new File([], '', {lastModified:undefined}).lastModified !== 1700000000123 ||
    new File([], '', {lastModified:Infinity}).lastModified !== 0 ||
    new File([], '', {lastModified:9223372036854775808}).lastModified !== -9223372036854775808 ||
    new File([], '', {lastModified:18446744073709551616}).lastModified !== 0) throw 'timestamp';
file;
"#, &mut NoHost).unwrap();
    let Value::Object(id) = file else { panic!("no File result"); };
    assert_eq!(runtime.objects[id].blob.as_ref().unwrap().bytes, b"A\x04\x05\xce\xb2");
}

#[test]
fn blob_stream_allocates_the_reader_promises_and_bytes_in_the_blob_realm() {
    let mut runtime = Runtime::for_capacity_test();
    let realm = runtime.allocate_intrinsic_realm().unwrap();
    let (blob, promise, view) = runtime.with_intrinsic_realm(Some(realm), |runtime| {
        let blob = runtime.execute("new Blob(['realm']);", &mut NoHost).unwrap();
        let promise = runtime.execute("Promise;", &mut NoHost).unwrap();
        let view = runtime.execute("Uint8Array;", &mut NoHost).unwrap();
        Ok((blob, promise, view))
    }).unwrap();
    runtime.define_global("foreignBlob", blob).unwrap();
    runtime.define_global("ForeignPromise", promise).unwrap();
    runtime.define_global("ForeignUint8Array", view).unwrap();
    runtime.execute(r#"
        var received=false;
        var stream=Blob.prototype.stream.call(foreignBlob);
        var reader=stream.getReader(), read=reader.read();
        if (!(read instanceof ForeignPromise)||!(reader.closed instanceof ForeignPromise)||
            read instanceof Promise) throw 'promise realm';
        read.then(function(result){
            received=!result.done&&result.value instanceof ForeignUint8Array&&
                !(result.value instanceof Uint8Array)&&result.value[0]===114;
        });
    "#, &mut NoHost).unwrap();
    let ticket = runtime.next_fetch_body_read().unwrap();
    runtime.begin_job();
    runtime.complete_fetch_body_read(ticket, &mut NoHost).unwrap();
    assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
    assert!(matches!(runtime.execute("received;", &mut NoHost).unwrap(), Value::Bool(true)));

    // The same realm now belongs to an inactive child document. NoHost
    // reports this handle inactive at the file-reading task boundary.
    runtime.window_realms.insert(90, Some(realm));
    runtime.execute(r#"
        var stale=false;
        foreignBlob.stream().getReader().read().then(
            function(){stale=true;}, function(){stale=true;});
    "#, &mut NoHost).unwrap();
    let inactive = runtime.next_fetch_body_read().unwrap();
    runtime.begin_job();
    runtime.complete_fetch_body_read(inactive, &mut NoHost).unwrap();
    assert!(runtime.next_fetch_body_read().is_none());
    assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
    assert!(matches!(runtime.execute("stale;", &mut NoHost).unwrap(), Value::Bool(false)));
}

#[test]
fn blob_stream_refusal_retires_reads_and_leaves_fresh_streams_available() {
    let mut runtime = Runtime::for_capacity_test();
    runtime.execute(r#"
        var called=0;
        var stream=new Blob([new Uint8Array(4096)]).stream(), reader=stream.getReader();
        function count(){called++;}
        reader.read().then(count,count);
        reader.read().then(count,count);
    "#, &mut NoHost).unwrap();
    let ticket = runtime.next_fetch_body_read().unwrap();
    let limit = runtime.limits.heap.retained_values;
    let used = runtime.value_bytes;
    let binary = runtime.retained_binary;
    runtime.limits.heap.retained_values = used;
    runtime.begin_job();
    let failure = runtime.complete_fetch_body_read(ticket, &mut NoHost).unwrap_err();
    assert!(failure.contains("Retained value limit"), "{failure}");
    assert!(runtime.invocation_failed_fatally());
    assert!(runtime.next_fetch_body_read().is_none());
    assert_eq!(runtime.retained_binary, binary);
    assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());

    runtime.limits.heap.retained_values = limit;
    runtime.execute(r#"
        if(called!==0) throw 'callback after fatal file read';
        new Blob(['R']).stream().getReader().read().then(function(result){
            if(result.done||result.value[0]!==82) throw 'recovery bytes';
            called++;
        });
    "#, &mut NoHost).unwrap();
    let next = runtime.next_fetch_body_read().unwrap();
    assert_ne!(next, ticket);
    runtime.begin_job();
    runtime.complete_fetch_body_read(next, &mut NoHost).unwrap();
    assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
    assert_eq!(runtime.execute("called;", &mut NoHost).unwrap().to_number(), 1.0);
}

#[test]
fn blob_stream_early_root_refusal_retires_sibling_reads_without_retiring_fetch() {
    let mut runtime = Runtime::for_capacity_test();
    runtime.execute(r#"
        var blobCallbacks=0, fetchCallbacks=0;
        var reader=new Blob(['pending']).stream().getReader();
        function delivered(){blobCallbacks++;}
        reader.read().then(delivered,delivered);
        var fetchBody=new Response('independent').blob();
        fetchBody.then(function(){fetchCallbacks=-1;});
        reader.read().then(delivered,delivered);
    "#, &mut NoHost).unwrap();
    let first = runtime.next_fetch_body_read().unwrap();
    runtime.begin_job();
    let previous = runtime.limits.heap.retained_values;
    // Exercise the production root allowance. Capacity fixtures normally
    // derive a separate root ceiling from the test-only call-depth limit.
    let previous_depth = runtime.limits.test_call_depth.take();
    runtime.limits.heap.retained_values = 0;
    let refusal = runtime.complete_fetch_body_read(first, &mut NoHost).unwrap_err();
    assert!(refusal.contains("Transient root-reference limit"), "{refusal}");
    assert!(runtime.invocation_failed_fatally());
    runtime.limits.heap.retained_values = previous;
    runtime.limits.test_call_depth = previous_depth;

    // A fatal checkpoint clears previously registered reactions. Observe the
    // preserved Fetch promise from a fresh job before completing its ticket.
    runtime.execute(r#"
        fetchBody.then(function(result){if(result.size===11) fetchCallbacks++;});
    "#, &mut NoHost).unwrap();
    let unrelated = runtime.next_fetch_body_read().unwrap();
    assert_ne!(unrelated, first);
    runtime.begin_job();
    runtime.complete_fetch_body_read(unrelated, &mut NoHost).unwrap();
    assert!(runtime.next_fetch_body_read().is_none());
    assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
    assert_eq!(
        runtime.execute("blobCallbacks+','+fetchCallbacks;", &mut NoHost).unwrap().to_text(),
        "0,1"
    );
}

#[test]
fn blob_whole_read_keeps_promise_and_binary_result_in_the_blob_realm() {
    let mut runtime = Runtime::for_capacity_test();
    let realm = runtime.allocate_intrinsic_realm().unwrap();
    let (blob, promise, buffer) = runtime.with_intrinsic_realm(Some(realm), |runtime| {
        Ok((
            runtime.execute("new Blob(['R']);", &mut NoHost).unwrap(),
            runtime.execute("Promise;", &mut NoHost).unwrap(),
            runtime.execute("ArrayBuffer;", &mut NoHost).unwrap(),
        ))
    }).unwrap();
    runtime.define_global("foreignBlob", blob).unwrap();
    runtime.define_global("ForeignPromise", promise).unwrap();
    runtime.define_global("ForeignArrayBuffer", buffer).unwrap();
    runtime.execute(r#"
        var delivered=false;
        var read=Blob.prototype.arrayBuffer.call(foreignBlob);
        if(!(read instanceof ForeignPromise)||read instanceof Promise) throw 'wrong Promise realm';
        read.then(function(buffer){
            delivered=buffer instanceof ForeignArrayBuffer&&!(buffer instanceof ArrayBuffer)&&
                new Uint8Array(buffer)[0]===82;
        });
    "#, &mut NoHost).unwrap();
    let generation = runtime.next_fetch_body_read().unwrap();
    runtime.begin_job();
    runtime.complete_fetch_body_read(generation, &mut NoHost).unwrap();
    assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
    assert!(matches!(runtime.execute("delivered;", &mut NoHost).unwrap(), Value::Bool(true)));
}

#[test]
fn blob_whole_read_late_work_refusal_releases_exact_input_and_recovers() {
    let mut runtime = Runtime::for_capacity_test();
    runtime.execute(r#"
        var callbacks=0;
        var blob=new Blob([new Uint8Array(4097)]);
        function delivered(){callbacks++;}
        blob.bytes().then(delivered,delivered);
    "#, &mut NoHost).unwrap();
    let first = runtime.next_fetch_body_read().unwrap();
    runtime.begin_job();
    runtime.complete_fetch_body_read(first, &mut NoHost).unwrap();
    let resumed = runtime.next_fetch_body_read().unwrap();
    assert_ne!(first, resumed);
    let bytes = runtime.value_bytes;
    let binary = runtime.retained_binary;
    let limit = runtime.limits.copy_bytes;
    runtime.limits.copy_bytes = 0;
    runtime.begin_job();
    let failure = runtime.complete_fetch_body_read(resumed, &mut NoHost).unwrap_err();
    assert!(failure.contains("String/copy work limit"), "{failure}");
    assert!(runtime.invocation_failed_fatally());
    assert!(runtime.next_fetch_body_read().is_none());
    assert!(runtime.value_bytes <= bytes - 4097);
    assert_eq!(runtime.retained_binary, binary);
    assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());

    runtime.limits.copy_bytes = limit;
    runtime.begin_job();
    runtime.execute(r#"
        if(callbacks!==0) throw 'callback after refusal';
        new Blob(['recover']).text().then(function(text){
            if(text!=='recover') throw 'unexpected result';
            callbacks++;
        });
    "#, &mut NoHost).unwrap();
    let recovery = runtime.next_fetch_body_read().unwrap();
    runtime.begin_job();
    runtime.complete_fetch_body_read(resumed, &mut NoHost).unwrap();
    assert_eq!(runtime.next_fetch_body_read(), Some(recovery));
    runtime.complete_fetch_body_read(recovery, &mut NoHost).unwrap();
    assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
    assert_eq!(runtime.execute("callbacks;", &mut NoHost).unwrap().to_number(), 1.0);
}

#[test]
fn blob_whole_read_text_admits_decoded_output_while_input_is_live() {
    let mut runtime = Runtime::for_capacity_test();
    runtime.execute(r#"
        var result;
        var source=new Uint8Array(4097);
        source.fill(255);
        var textBlob=new Blob([source]);
        textBlob.text().then(function(value){result=value;},function(){result='rejected';});
    "#, &mut NoHost).unwrap();
    let first = runtime.next_fetch_body_read().unwrap();
    runtime.begin_job();
    runtime.complete_fetch_body_read(first, &mut NoHost).unwrap();
    let resumed = runtime.next_fetch_body_read().unwrap();

    let original_limit = runtime.limits.heap.retained_values;
    let live_bytes = runtime.value_bytes;
    // The replacement string has 12,291 UTF-8 bytes. It fits once the
    // 4,097-byte input is freed, but the two must fit together during decoding.
    runtime.limits.heap.retained_values = live_bytes + 10_240;
    runtime.begin_job();
    let failure = runtime.complete_fetch_body_read(resumed, &mut NoHost).unwrap_err();
    assert!(failure.contains("retained storage allowance"), "{failure}");
    assert!(runtime.next_fetch_body_read().is_none());
    assert!(runtime.value_bytes <= live_bytes - 4097);

    runtime.limits.heap.retained_values = original_limit;
    runtime.begin_job();
    assert!(matches!(runtime.execute("result;", &mut NoHost).unwrap(), Value::Undefined));
    runtime.execute("textBlob.text().then(function(value){result=value;});", &mut NoHost).unwrap();
    for _ in 0..2 {
        let ticket = runtime.next_fetch_body_read().unwrap();
        runtime.begin_job();
        runtime.complete_fetch_body_read(ticket, &mut NoHost).unwrap();
        assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
    }
    assert_eq!(runtime.execute("result.length;", &mut NoHost).unwrap().to_number(), 4097.0);
}

#[test]
fn file_converts_bindings_in_order_and_rejects_forged_receivers() {
    let mut runtime = Runtime::for_test();
    let file = runtime.execute(r#"
var trace = '', bytes = new Uint8Array([11]);
var part = {toString(){trace += 'p'; return 'A';}};
var name = {toString(){trace += 'n'; return 'file';}};
var options = {
    get endings(){trace += 'e';return 'transparent';},
    get type(){trace += 't';return 'TEST/X';},
    get lastModified(){trace += 'm';return {valueOf(){trace += 'v';return 42;}};}
};
function Target() {}
var bound = Target.bind(null);
Object.defineProperty(bound, 'prototype', {
    get(){trace += 'r'; bytes[0] = 77; return File.prototype;}
});
var file = Reflect.construct(File, [[part,bytes], name, options], bound);
if (trace !== 'pnetmvr' || file.name !== 'file' || file.lastModified !== 42) throw trace;
var nameGetter = Object.getOwnPropertyDescriptor(File.prototype, 'name');
var dateGetter = Object.getOwnPropertyDescriptor(File.prototype, 'lastModified');
if (!nameGetter.enumerable || !dateGetter.configurable || nameGetter.set !== undefined ||
    dateGetter.set !== undefined) throw 'readonly';
var rejected = 0, marker = {};
try { File([], 'name'); } catch(e) { if(e instanceof TypeError) rejected++; }
try { new File([part]); } catch(e) { if(e instanceof TypeError) rejected++; }
try { new File(undefined, name); } catch(e) { if(e instanceof TypeError) rejected++; }
try { nameGetter.get.call(new Blob()); } catch(e) { if(e instanceof TypeError) rejected++; }
try { dateGetter.get.call(Object.create(File.prototype)); } catch(e) { if(e instanceof TypeError) rejected++; }
try { new File([], name, {get lastModified(){throw marker;}}); } catch(e) { if(e===marker) rejected++; }
if (rejected !== 6 || trace !== 'pnetmvrn') throw 'rejection order';
file;
"#, &mut NoHost).unwrap();
    let Value::Object(id) = file else { panic!("no File result"); };
    assert_eq!(runtime.objects[id].blob.as_ref().unwrap().bytes, b"AM");
}

#[test]
fn file_realms_use_native_inheritance_and_the_new_target_fallback() {
    let mut runtime = Runtime::for_capacity_test();
    let realm = runtime.allocate_intrinsic_realm().unwrap();
    let (foreign, file_constructor, blob_constructor, target) = runtime.with_intrinsic_realm(Some(realm), |runtime| {
        let foreign = runtime.execute("new File(['other realm'], 'foreign', {lastModified:3});", &mut NoHost).unwrap();
        let file_constructor = runtime.execute("File;", &mut NoHost).unwrap();
        let blob_constructor = runtime.execute("Blob;", &mut NoHost).unwrap();
        let target = runtime.execute("function Target() {} Target.prototype = 3; Target;", &mut NoHost).unwrap();
        Ok((foreign, file_constructor, blob_constructor, target))
    }).unwrap();
    runtime.define_global("foreignFile", foreign).unwrap();
    runtime.define_global("ForeignFile", file_constructor).unwrap();
    runtime.define_global("ForeignBlob", blob_constructor).unwrap();
    runtime.define_global("ForeignTarget", target).unwrap();
    let copied = runtime.execute(r#"
if (!(foreignFile instanceof ForeignFile) || !(foreignFile instanceof ForeignBlob) ||
    foreignFile instanceof File || Object.getPrototypeOf(ForeignFile) !== ForeignBlob) throw 'realm';
var getter = Object.getOwnPropertyDescriptor(File.prototype, 'name').get;
if (getter.call(foreignFile) !== 'foreign') throw 'foreign brand';
var copied = Reflect.construct(File, [[foreignFile], 'renamed'], ForeignTarget);
if (Object.getPrototypeOf(copied) !== ForeignFile.prototype || copied.name !== 'renamed') throw 'fallback';
copied;
"#, &mut NoHost).unwrap();
    let Value::Object(id) = copied else { panic!("no File result"); };
    assert_eq!(runtime.objects[id].blob.as_ref().unwrap().bytes, b"other realm");
}


#[test]
fn file_storage_refusal_does_not_publish_and_fresh_job_recovers() {
    let mut runtime = Runtime::for_test();
    runtime.ensure_global_intrinsics("File").unwrap();
    let part_source = runtime.execute("['payload']", &mut NoHost).unwrap();
    let previous_limit = runtime.limits.heap.retained_values;
    let bytes_before = runtime.value_bytes;
    let name = "file".repeat(512);
    let name_len = name.len();
    let inputs = [part_source, Value::String(name)];
    runtime.limits.heap.retained_values = bytes_before + 512;
    let message = runtime.blob_construct(blob_api::Op::FileConstructor, &inputs, None, &mut NoHost)
        .unwrap_err().display();
    assert!(message.contains("retained storage"), "{message}");
    // The array iterator may independently charge its result properties.
    assert!(runtime.value_bytes < bytes_before + name_len);
    assert!(runtime.objects.iter().all(|object| {
        object.blob.as_ref().is_none_or(|data| data.file.is_none())
    }));
    runtime.limits.heap.retained_values = previous_limit;
    runtime.begin_job();
    let file = runtime.blob_construct(blob_api::Op::FileConstructor, &inputs, None, &mut NoHost).unwrap();
    let Value::Object(id) = file else { panic!("no File result"); };
    let data = runtime.objects[id].blob.as_ref().unwrap();
    assert_eq!(data.bytes, b"payload");
    assert_eq!(data.file.as_ref().unwrap().name.len(), name_len);
}
