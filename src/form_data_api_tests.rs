use super::*;

struct NoHost;
const TEST_REQUEST_OWNER: u32 = 9;

impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { Err("No host read".into()) }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { Err("No host write".into()) }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { Err("No host call".into()) }
    fn date_now(&mut self) -> Result<f64, String> { Ok(1_700_000_000_123.0) }
    fn validate_fetch_request_owner(&self, owner: u32) -> Result<(), String> {
        if owner == TEST_REQUEST_OWNER {
            Ok(())
        } else {
            Err("Unknown test Request owner".into())
        }
    }
}

#[test]
fn form_data_ordered_entries_duplicates_set_and_deletion() {
    let mut runtime = Runtime::for_test();
    runtime.execute(r#"
var data = new FormData();
if (FormData.length !== 0 || Object.prototype.toString.call(data) !== '[object FormData]' ||
    Object.keys(data).length !== 0 || data.get('missing') !== null || data.getAll('missing').length ||
    data.has('missing') || data.entries !== data[Symbol.iterator]) throw 'empty';
data.append('x', 'one');
data.append('Y', null);
data.append('x', 'two');
data.append('z', undefined);
if (data.get('x') !== 'one' || data.getAll('x').join('|') !== 'one|two' ||
    Array.from(data.keys()).join('|') !== 'x|Y|x|z') throw 'duplicates';
data.set('x', 'three');
data.set('new', 7);
if (Array.from(data).map(function(pair){return pair.join(':');}).join('|') !==
    'x:three|Y:null|z:undefined|new:7') throw 'replace in place';
data.delete('Y');
data.append('bad\uD800', '\uD800');
if (data.has('Y') || data.get('bad\uFFFD') !== '\uFFFD') throw 'scalar values';
"#, &mut NoHost).unwrap();
}

#[test]
fn form_data_file_identity_renaming_and_blob_defaults() {
    let mut runtime = Runtime::for_test();
    let result = runtime.execute(r#"
var data = new FormData();
var file = new File(['file bytes'], 'original', {type:'X/FILE',lastModified:-4});
var blob = new Blob(['blob bytes'], {type:'X/BLOB'});
data.append('same', file);
data.append('renamed', file, 'C:/absent/name\uD800');
data.append('default', blob);
data.append('explicit', blob, undefined);
var renamed = data.get('renamed'), synthesized = data.get('default');
if (data.get('same') !== file || data.getAll('same')[0] !== file ||
    renamed === file || renamed.name !== 'C:/absent/name\uFFFD' || renamed.lastModified !== -4 ||
    renamed.type !== 'x/file' || !(renamed instanceof File) ||
    synthesized === blob || !(synthesized instanceof File) || !(synthesized instanceof Blob) ||
    synthesized.name !== 'blob' || synthesized.lastModified !== 1700000000123 ||
    synthesized.type !== 'x/blob' || data.get('explicit').name !== 'blob') throw 'File handling';
var reused = new Blob([renamed,synthesized]);
if (reused.size !== 20) throw 'bytes';
reused;
"#, &mut NoHost).unwrap();
    let Value::Object(id) = result else { panic!("no Blob"); };
    assert_eq!(runtime.objects[id].blob.as_deref().unwrap().bytes(), b"file bytesblob bytes");
}

#[test]
fn form_data_iteration_and_callbacks_observe_mutation() {
    let mut runtime = Runtime::for_test();
    runtime.execute(r#"
var args = new FormData();
args.append('a', '1');
var iterator = args.entries(), first = iterator.next();
if (first.done || first.value[0] !== 'a' || first.value[1] !== '1' ||
    iterator[Symbol.iterator]() !== iterator || !iterator.next().done ||
    Object.prototype.toString.call(iterator) !== '[object FormData Iterator]') throw 'iterator';
args.append('b', '2');
if (iterator.next().value[0] !== 'b' || !iterator.next().done) throw 'live index';
var seen = '', receiver = {};
args.forEach(function(value,key,source) {
    if (this !== receiver || source !== args) throw 'callback';
    seen += key + value;
    if (key === 'a') source.append('c', '3');
    if (key === 'b') source.set('c', '4');
}, receiver);
if (seen !== 'a1b2c4' || Array.from(args.values()).join('') !== '124') throw 'order';
"#, &mut NoHost).unwrap();
}

#[test]
fn form_data_refusal_checks_receiver_and_reentrant_conversions() {
    let mut runtime = Runtime::for_test();
    runtime.execute(r#"
var data = new FormData(), calls = '', marker = {};
var key = {toString(){calls += 'n';return 'key';}};
var value = {toString(){calls += 'v';data.append('side', 'kept');return 'new';}};
var rejections = 0;
try { FormData(); } catch(e) { if(e instanceof TypeError) rejections++; }
try { new FormData(null); } catch(e) { if(e instanceof TypeError) rejections++; }
try { data.append(key); } catch(e) { if(e instanceof TypeError) rejections++; }
try { data.append.call(Object.create(FormData.prototype), key, value); } catch(e) {
    if(e instanceof TypeError) rejections++;
}
try { data.keys().next.call({}); } catch(e) { if(e instanceof TypeError) rejections++; }
if (rejections !== 5 || calls) throw 'receiver';
data.set(key, value);
try { data.append(key, 'text', 'filename'); } catch(e) { if(e instanceof TypeError) rejections++; }
try { data.set('key', new Blob(), {toString(){throw marker;}}); } catch(e) {
    if(e === marker) rejections++;
}
if (rejections !== 7 || calls !== 'nvn' || data.get('key') !== 'new' ||
    data.get('side') !== 'kept' || data.getAll('key').length !== 1) throw 'conversion effects';
"#, &mut NoHost).unwrap();
}

#[test]
fn form_data_cross_realm_construct_and_genuine_receivers() {
    let mut runtime = Runtime::for_capacity_test();
    let realm = runtime.allocate_intrinsic_realm().unwrap();
    let (foreign, constructor, target) = runtime.with_intrinsic_realm(Some(realm), |runtime| {
        let foreign = runtime.execute("var f = new FormData(); f.append('far', 'foreign'); f;", &mut NoHost).unwrap();
        let constructor = runtime.execute("FormData;", &mut NoHost).unwrap();
        let target = runtime.execute("function Target() {} Target.prototype=3; Target;", &mut NoHost).unwrap();
        Ok((foreign, constructor, target))
    }).unwrap();
    runtime.define_global("foreign", foreign).unwrap();
    runtime.define_global("ForeignFormData", constructor).unwrap();
    runtime.define_global("ForeignTarget", target).unwrap();
    runtime.execute(r#"
if (!(foreign instanceof ForeignFormData) || foreign instanceof FormData ||
    FormData.prototype.get.call(foreign,'far') !== 'foreign') throw 'realm authority';
var data = Reflect.construct(FormData, [], ForeignTarget);
if (Object.getPrototypeOf(data) !== ForeignFormData.prototype ||
    FormData.prototype.has.call(data,'far')) throw 'fallback';
"#, &mut NoHost).unwrap();
}

#[test]
fn form_data_refuses_growth_without_mutating_published_entries_and_recovers() {
    let mut runtime = Runtime::for_test();
    let data = runtime.execute("var d = new FormData(); d.append('stable', 'short'); d;", &mut NoHost).unwrap();
    let Value::Object(id) = data else { panic!("no FormData"); };
    let baseline = runtime.value_bytes;
    let old_limit = runtime.limits.heap.retained_values;
    let input = [Value::String("stable".into()), Value::String("x".repeat(1024))];
    runtime.limits.heap.retained_values = baseline + 100;
    let error = runtime.form_data_builtin(Op::Set, &input, Value::Object(id), &mut NoHost).unwrap_err();
    assert!(error.display().contains("retained storage"));
    assert_eq!(runtime.value_bytes, baseline);
    assert_eq!(runtime.form_data_entries(id).len(), 1);
    assert!(matches!(&runtime.form_data_entries(id)[0].value, EntryValue::Text(text) if text == "short"));
    runtime.limits.heap.retained_values = old_limit;
    runtime.begin_job();
    runtime.form_data_builtin(Op::Set, &input, Value::Object(id), &mut NoHost).unwrap();
    assert_eq!(runtime.form_data_entries(id).len(), 1);
    assert!(matches!(&runtime.form_data_entries(id)[0].value, EntryValue::Text(text) if text.len() == 1024));
}

#[test]
fn form_data_native_objects_refuse_unsupported_adapters_without_author_coercion() {
    let mut runtime = Runtime::for_test();
    runtime.bind_browser_global(TEST_REQUEST_OWNER).unwrap();
    let data = runtime.execute(r#"
var hits = 0, data = new FormData();
data.append('key', 'value');
Object.defineProperty(data, 'author', {enumerable:true, get(){hits++; return 1;}});
data.toString = function(){hits++; return 'not form data';};
data;
"#, &mut NoHost).unwrap();
    let Value::Object(id) = data else { panic!("no FormData"); };
    let iterator = runtime.form_data_builtin(Op::Entries, &[], Value::Object(id), &mut NoHost).unwrap();
    let Value::Object(iterator) = iterator else { panic!("no iterator"); };
    for native_id in [id, iterator] {
        assert!(runtime.serialize_history_graph(native_id, usize::MAX, &mut NoHost).is_err());
        let plain = runtime.new_object(None).unwrap();
        assert!(runtime.new_ordinary_proxy(&Value::Object(native_id), &Value::Object(plain)).is_err());
        assert!(runtime.new_ordinary_proxy(&Value::Object(plain), &Value::Object(native_id)).is_err());
    }
    let body = runtime.fetch_body_input(Value::Object(id), &mut NoHost).unwrap();
    assert!(matches!(body, super::super::fetch_body::Input::FormData(actual) if actual == id));
    let before = (runtime.objects.len(), runtime.properties, runtime.value_bytes);
    let error = runtime.fetch_body_extract(body, &mut NoHost).unwrap_err();
    assert!(error.display().contains("Multipart entropy is not available"));
    assert_eq!((runtime.objects.len(), runtime.properties, runtime.value_bytes), before);
    runtime.execute(r#"
if (hits || data.get('key') !== 'value') throw 'native admission';
"#, &mut NoHost).unwrap();
}

#[test]
fn form_data_late_result_refusal_releases_allocations_without_advancing_iterator() {
    let mut runtime = Runtime::for_test();
    let data = runtime.execute(
        "var d = new FormData(); d.append('key','one'); d.append('key','two'); d;", &mut NoHost,
    ).unwrap();
    let iterator = runtime.form_data_builtin(Op::Entries, &[], data.clone(), &mut NoHost).unwrap();
    let Value::Object(iterator_id) = iterator else { panic!("no iterator"); };
    let before = (runtime.objects.len(), runtime.properties, runtime.value_bytes);
    let ceiling = runtime.limits.heap.properties;
    let key = [Value::String("key".into())];

    runtime.limits.heap.properties = before.1 + 1;
    assert!(runtime.form_data_builtin(Op::GetAll, &key, data.clone(), &mut NoHost).is_err());
    assert_eq!(before, (runtime.objects.len(), runtime.properties, runtime.value_bytes));

    runtime.limits.heap.properties = before.1 + 3;
    assert!(runtime.form_data_builtin(Op::Next, &[], Value::Object(iterator_id), &mut NoHost).is_err());
    assert_eq!(before, (runtime.objects.len(), runtime.properties, runtime.value_bytes));
    assert!(matches!(runtime.objects[iterator_id].form_data.as_deref().unwrap().0,
        State::Iterator { index: 0, .. }));

    runtime.limits.heap.properties = ceiling;
    runtime.begin_job();
    runtime.define_global("savedIterator", Value::Object(iterator_id)).unwrap();
    runtime.execute(
        "if (savedIterator.next().value[1] !== 'one' || d.getAll('key').length !== 2) throw 'recovery';",
        &mut NoHost,
    ).unwrap();
}
