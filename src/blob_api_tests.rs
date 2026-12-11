use super::*;

struct NoHost;

impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { Err("No host read".into()) }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { Err("No host write".into()) }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { Err("No host call".into()) }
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
    let failure = runtime.blob_construct(&[], None, &mut NoHost).unwrap_err();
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
