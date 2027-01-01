use super::script_heap::{slot, FreeSlots, ObjectHeap, Slots, STALE_USE_IS_REPORTED};
use super::*;

struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected get") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected set") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected call") }
}

/// A document whose slots are nearly used up by dropped objects, collected
/// once, so that the next objects take freed slots.
fn with_freed_slots() -> Runtime {
    let mut runtime = Runtime::for_test();
    runtime.begin_job();
    runtime.execute("var kept={mark:1};JSON.parse('[1]');Promise.resolve(1);/x/.exec('x');0;", &mut NoHost).unwrap();
    runtime.limits.heap.objects = runtime.objects.len() + 400;
    runtime.execute("for(var i=0;i<900;i++){var dropped={a:i};}var last={mark:2};0;", &mut NoHost).unwrap();
    assert!(runtime.free_objects.len() > 50, "{} free", runtime.free_objects.len());
    runtime
}

impl Runtime {
    /// Free what nothing refers to, use up the freed slots, and leave room for
    /// `spare` more objects. A collection then finds nothing, so a test can
    /// reach the refusal of an object that does not fit.
    pub(super) fn fill_object_slots(&mut self, spare: usize) {
        let steps = self.steps;
        self.collect_in_test().unwrap();
        while !self.free_objects.is_empty() {
            let id = self.new_object(None).unwrap();
            self.pin_exported_value(&Value::Object(id));
        }
        self.steps = steps;
        self.limits.heap.objects = self.objects.len() + spare;
    }
}

/// Do something with a stale handle as a page does, where it is reported and
/// does not stop the test.
fn reported<T>(action: impl FnOnce() -> T) -> T {
    STALE_USE_IS_REPORTED.set(true);
    let result = action();
    STALE_USE_IS_REPORTED.set(false);
    result
}

#[test]
fn an_old_object_handle_never_reaches_the_next_object() {
    let mut runtime = with_freed_slots();
    let Value::Object(old) = runtime.execute("({secret:1});", &mut NoHost).unwrap() else { panic!("no object") };
    runtime.exported_object_roots.clear();
    runtime.collect_in_test().unwrap();
    let mut next = old;
    while slot(next) != slot(old) || next == old { next = runtime.new_object(None).unwrap(); }
    runtime.set_property(next, "other".into(), Value::Number(2.0)).unwrap();
    assert!(runtime.objects.get(old).is_none() && runtime.object(old).is_err());
    assert!(!runtime.objects.had_stale_use());
    reported(|| {
        assert!(runtime.objects[old].properties.is_empty());
        runtime.objects[old].length = Some(7);
    });
    assert_eq!((runtime.objects[next].properties.len(), runtime.objects[next].length), (1, None));
    assert!(runtime.objects.had_stale_use());
}

#[test]
fn an_old_function_handle_never_reaches_the_next_function() {
    let mut runtime = Runtime::for_test();
    let first = runtime.insert_function_slot(Function::Native(Builtin::IsNaN)).unwrap();
    runtime.function_properties[first.id] = 0;
    runtime.rollback_unpublished_function(first).unwrap();
    let second = runtime.insert_function_slot(Function::Native(Builtin::IsFinite)).unwrap();
    let (old, next) = (first.id, second.id);
    assert!(slot(old) == slot(next) && old != next);
    assert!(runtime.functions.get(old).is_none() && !runtime.function_is_occupied(old) && runtime.function_is_occupied(next));
    reported(|| {
        assert!(matches!(runtime.functions[old], Function::Vacant));
        assert_eq!((runtime.function_properties[old], runtime.function_realms[old]), (usize::MAX, None));
        runtime.functions[old] = Function::Native(Builtin::IsNaN);
    });
    assert!(matches!(runtime.functions[next], Function::Native(Builtin::IsFinite)));
    assert!(runtime.check_handles().is_err());
}

#[test]
fn an_old_scope_handle_never_reaches_the_next_scope() {
    let mut runtime = Runtime::for_test();
    let old = runtime.new_environment(0, false).unwrap();
    runtime.put_binding(old, "secret".into(), Some(Value::Number(1.0)), Declaration::Let, false).unwrap();
    runtime.release_environment(old);
    let next = runtime.new_environment(0, false).unwrap();
    assert!(slot(old) == slot(next) && old != next);
    assert!(runtime.environments.get(old).is_none() && runtime.environments.get(next).is_some());
    reported(|| {
        assert!(runtime.environment(old).bindings.is_empty() && runtime.environment(old).parent.is_none());
        runtime.environment_mut(old).captured = false;
    });
    assert!(runtime.environment(next).bindings.is_empty());
    assert!(runtime.check_handles().is_err());
}

#[test]
fn use_of_an_old_handle_ends_the_script_with_a_fault() {
    let mut runtime = Runtime::for_test();
    let Value::Object(old) = runtime.execute("({});", &mut NoHost).unwrap() else { panic!("no object") };
    runtime.exported_object_roots.clear();
    runtime.begin_job();
    runtime.collect_in_test().unwrap();
    // The script holds a value that it must not have. It cannot catch the fault.
    runtime.put_binding(0, "lost".into(), Some(Value::Object(old)), Declaration::Var, true).unwrap();
    let error = reported(|| runtime.execute("var after=0;try{lost.x;for(var i=0;i<1000;i++);}catch(e){}after=1;", &mut NoHost)).unwrap_err();
    assert!(error.contains("already freed") || error.contains("Invalid object handle"), "{error}");
    let error = reported(|| {
        let _ = runtime.objects[old].extensible;
        runtime.begin_job();
        runtime.execute("1;", &mut NoHost)
    }).unwrap_err();
    assert!(error.contains("already freed"), "{error}");
}

#[test]
fn a_slot_without_generations_left_is_not_used_again() {
    let mut slots: Slots<&str> = Slots::default();
    let first = slots.push("first");
    let last = slots.exhaust_for_test(first);
    assert_eq!(slots.retire(last), None);
    assert!(slots.get(last).is_none());
    let next = slots.push("next");
    assert!(slot(next) == 1 && slots.get(next) == Some(&"next"));
    // Removing it would leave no generation for the slot after it.
    let end = slots.exhaust_for_test(next);
    assert!(!slots.remove_last(end) && slots.len() == 2);
}

impl Runtime {
    pub(crate) fn object_slots_for_test(&self) -> (usize, usize) {
        (self.objects.len() - self.free_objects.len(), self.free_objects.len())
    }
}

/// What the accounting says against what the objects hold.
fn property_drift(runtime: &Runtime) -> isize {
    let held: usize = runtime.objects.iter().map(|object| object.properties.len() + object.symbol_properties.len()).sum();
    runtime.properties as isize - held as isize
}

#[test]
fn slots_are_reused_and_given_back() {
    let mut heap = ObjectHeap::default();
    let mut free = FreeSlots::default();
    let first = heap.insert(Object::blank(), &mut free);
    let second = heap.insert(Object::blank(), &mut free);
    let third = heap.insert(Object::blank(), &mut free);
    heap.discard(second, &mut free);
    assert_eq!((heap.len(), free.len()), (3, 1));
    assert!(heap.get(second).is_none() && heap.get(first).is_some() && heap.get(9).is_none());
    // Both a reused and an added slot are given back.
    let before = heap.checkpoint();
    assert!(!heap.created_since(&before));
    let reused = heap.insert(Object { length: Some(1), ..Object::blank() }, &mut free);
    assert!(slot(reused) == slot(second) && reused != second && heap.get(second).is_none());
    assert!(heap.is_newest(reused) && !heap.is_newest(third));
    let fourth = heap.insert(Object::blank(), &mut free);
    assert_eq!((slot(fourth), free.len()), (3, 0));
    let inner = heap.checkpoint();
    let undone = heap.insert(Object::blank(), &mut free);
    assert_eq!(slot(undone), 4);
    heap.roll_back(&inner, &mut free);
    assert_eq!((heap.len(), free.len()), (4, 0));
    // A slot that is added again does not take back an old handle.
    let again = heap.insert(Object::blank(), &mut free);
    assert!(slot(again) == 4 && again != undone && heap.get(undone).is_none());
    heap.roll_back(&inner, &mut free);
    assert!(heap.created_since(&before));
    heap.roll_back(&before, &mut free);
    assert_eq!((heap.len(), free.len()), (3, 1));
    assert!(heap.get(second).is_none() && heap.get(reused).is_none() && heap.get(third).is_some());
    // The last slot is removed if it was added, and freed if it was reused.
    heap.discard(third, &mut free);
    assert_eq!((heap.len(), free.len()), (2, 1));
    let last = heap.insert(Object::blank(), &mut free);
    assert!(slot(last) == slot(second) && last != second && last != reused);
    heap.discard(last, &mut free);
    assert_eq!((heap.len(), free.len()), (2, 1));
}

#[test]
fn a_handle_left_behind_in_the_free_list_is_not_used() {
    let mut heap = ObjectHeap::default();
    let mut free = FreeSlots::default();
    heap.insert(Object::blank(), &mut free);
    free.push(0);
    free.push(7);
    assert_eq!(heap.insert(Object::blank(), &mut free), 1);
    assert!(free.is_empty());
}

#[test]
#[should_panic(expected = "was used after it was freed")]
fn use_of_a_freed_object_fails() {
    let mut heap = ObjectHeap::default();
    let mut free = FreeSlots::default();
    let id = heap.insert(Object::blank(), &mut free);
    heap.insert(Object::blank(), &mut free);
    heap.discard(id, &mut free);
    let _ = heap[id].extensible;
}

#[test]
fn a_failed_parse_gives_back_objects_in_reused_slots() {
    let mut runtime = with_freed_slots();
    let drift = property_drift(&runtime);
    let occupied = runtime.objects.len() - runtime.free_objects.len();
    for _ in 0..5 {
        runtime.execute("try{JSON.parse('{\"a\":{\"b\":[1,2,{\"c\":3}]},\"d\":');throw 1;}catch(e){if(!(e instanceof SyntaxError))throw e;}0;", &mut NoHost).unwrap();
    }
    assert_eq!(property_drift(&runtime), drift);
    // Each error object stays, with its own few properties.
    let added = runtime.objects.len() - runtime.free_objects.len() - occupied;
    assert!(added <= 5, "{added} objects stayed");
    runtime.execute("if(kept.mark!==1||last.mark!==2)throw 'kept';0;", &mut NoHost).unwrap();
}

#[test]
fn a_discarded_promise_in_a_reused_slot_leaves_other_objects_alone() {
    let mut runtime = with_freed_slots();
    let (slots, free, values) = (runtime.objects.len(), runtime.free_objects.len(), runtime.value_bytes);
    let last = runtime.objects.iter().last().map(|object| (object.properties.len(), object.length));
    let (token, _) = runtime.new_unpublished_native_promise().unwrap();
    assert_eq!((runtime.objects.len(), runtime.free_objects.len()), (slots, free - 1), "the promise took a freed slot");
    runtime.discard_unpublished_native_promise(&token);
    assert_eq!((runtime.objects.len(), runtime.free_objects.len(), runtime.value_bytes), (slots, free, values));
    assert_eq!(runtime.objects.iter().last().map(|object| (object.properties.len(), object.length)), last);
    runtime.execute("if(kept.mark!==1||last.mark!==2)throw 'kept';0;", &mut NoHost).unwrap();
}

/// Collect before every new object while `action` runs.
pub(super) fn with_constant_collection<T>(action: impl FnOnce() -> T) -> T {
    transient_roots::COLLECT_FOR_EVERY_OBJECT.set(true);
    let result = action();
    transient_roots::COLLECT_FOR_EVERY_OBJECT.set(false);
    result
}

/// Run a page script that has to set `done` to true, by the end of its
/// microtasks, while every new object causes a collection.
fn run_page_with_constant_collection(source: &str) {
    run_page_at_with_constant_collection(None, source);
}

fn run_page_at_with_constant_collection(location: Option<&crate::navigation::Location>, source: &str) {
    let mut doc = crate::html::parse("<!doctype html><body><p id=p>text</p></body>");
    doc.scripting_enabled = true;
    let mut forms = crate::forms::Forms::new(&doc);
    let mut page = crate::scripting::Page::new();
    let script = crate::loader::Script { node: 0, label: "script".into(), source: source.into() };
    let ran = with_constant_collection(|| {
        if let Some(location) = location { page.set_location(location); }
        page.start(&mut doc, &mut forms, &[script])
    });
    assert_eq!(ran.errors, 0, "{}", page.report());
    let checked = page.console_eval(&mut doc, &mut forms, "if(done!==true)throw 'not done: '+done;");
    assert_eq!(checked.errors, 0, "{}", page.report());
}

#[test]
fn mutation_records_survive_a_collection_while_they_are_built() {
    run_page_with_constant_collection("var done='no callback',p=document.getElementById('p');
        new MutationObserver(function(records){
            if(records.length!==3||records[0].attributeName!=='title'||records[1].attributeName!=='id'||records[2].type!=='childList')throw 'records';
            done=true;
        }).observe(p,{attributes:true,childList:true});
        p.setAttribute('title','1');p.setAttribute('id','q');p.appendChild(document.createElement('i'));");
}

#[test]
fn an_interface_survives_a_collection_while_it_is_set_up() {
    run_page_with_constant_collection("var Reader=globalThis.ReadableStreamDefaultReader;
        var stream=new Blob(['Z']).stream(),reader=new Reader(stream);
        var done=Reader.prototype!==ReadableStream.prototype&&!('getReader' in reader)&&reader instanceof Reader&&reader.closed instanceof Promise&&
            Object.getPrototypeOf(stream)===ReadableStream.prototype&&typeof reader.read==='function';");
}

#[test]
fn a_state_graph_survives_a_collection_while_it_is_rebuilt() {
    let mut runtime = Runtime::for_test();
    let Value::Object(root) = runtime.execute("var part={n:1};var graph={left:part,right:part,list:[{n:2},{n:3}]};graph;", &mut NoHost).unwrap()
        else { panic!("no object") };
    let graph = runtime.serialize_history_graph(root, usize::MAX, &mut NoHost).unwrap();
    runtime.begin_job();
    let rebuilt = with_constant_collection(|| runtime.history_graph_value(&graph, &mut NoHost)).unwrap();
    runtime.define_global("rebuilt", rebuilt).unwrap();
    runtime.execute("if(rebuilt===graph||rebuilt.left!==rebuilt.right||rebuilt.left.n!==1||rebuilt.list.length!==2||rebuilt.list[0].n!==2||rebuilt.list[1].n!==3)throw 'graph';0;", &mut NoHost).unwrap();
}

#[test]
fn unhandled_rejections_are_reported_past_freed_slots() {
    let mut runtime = with_freed_slots();
    runtime.execute("Promise.reject('first');0;", &mut NoHost).unwrap();
    assert_eq!(runtime.microtask_checkpoint(&mut NoHost).unwrap(), ["Unhandled Promise rejection: first"]);
    assert!(runtime.free_objects.len() > 0);
}

/// A page whose timer drops `count` objects in every turn.
fn page_with_dropping_timer(count: usize, extra: &str) -> (crate::html::Document, crate::forms::Forms, crate::scripting::Page) {
    let mut doc = crate::html::parse("<!doctype html><body><p id=out>none</p></body>");
    doc.scripting_enabled = true;
    let mut forms = crate::forms::Forms::new(&doc);
    let mut page = crate::scripting::Page::new();
    let source = format!("var turn=0,out=document.getElementById('out');{extra}
        function work(){{turn++;var data=[];for(var i=0;i<{count};i++)data.push({{turn:turn,text:'value '+i}});out.textContent=data[1].text+' '+turn;}}");
    let ran = page.start(&mut doc, &mut forms, &[crate::loader::Script { node: 0, label: "script".into(), source }]);
    assert_eq!(ran.errors, 0, "{}", page.report());
    (doc, forms, page)
}

#[test]
fn objects_dropped_by_a_timer_are_freed_between_its_turns() {
    let (mut doc, mut forms, mut page) = page_with_dropping_timer(100, "");
    let mut most = 0;
    for _ in 0..600 {
        let turn = page.console_eval(&mut doc, &mut forms, "work();");
        assert_eq!(turn.errors, 0, "{}", page.report());
        most = most.max(page.object_slots_for_test().0);
    }
    // 60,000 objects were made. The heap grows by 16,384 at most before a
    // collection, on top of what the document itself needs.
    assert!(most < 24_000, "{most} slots");
}

#[test]
fn objects_that_only_native_state_holds_survive_the_turns_of_a_page() {
    let (mut doc, mut forms, mut page) = page_with_dropping_timer(100, r#"
        var kept={n:1},map=new Map([[{k:1},{v:2}]]),weak=new WeakMap(),key={},settled=0,heard=0,aborted;
        weak.set(key,{w:3});
        var closure=(function(){var inner={c:4};return function(){return inner.c;};})();
        var release,pending=new Promise(function(resolve){release=resolve;});
        (function(){var held={p:5};pending.then(function(value){settled=held.p+value.r;});})();
        (function(){var held={h:6};out.addEventListener('ping',function(event){heard=held.h+event.detail.d;});})();
        (function(){var held={s:7};var control=new AbortController();control.signal.addEventListener('abort',function(){aborted=held.s+control.signal.reason.a;});globalThis.stop=function(){control.abort({a:1});};})();
        var generator=(function*(){var held={g:8};yield 1;yield held.g;})();generator.next();
        var bound=(function(first){return this.t+first.f;}).bind({t:9},{f:1});
        (function(){var held={o:10};new MutationObserver(function(records){globalThis.seen=held.o+records.length;}).observe(out,{attributes:true});})();
        setTimeout(function(argument){globalThis.late=argument.z;},0,{z:11});
    "#);
    for _ in 0..600 {
        assert_eq!(page.console_eval(&mut doc, &mut forms, "work();").errors, 0, "{}", page.report());
    }
    let occupied = page.object_slots_for_test().0;
    assert!(occupied < 24_000, "{occupied} slots: nothing was freed");
    let used = page.console_eval(&mut doc, &mut forms, "release({r:1});out.dispatchEvent(new CustomEvent('ping',{detail:{d:2}}));stop();out.title='x';");
    assert_eq!(used.errors, 0, "{}", page.report());
    let start = std::time::Instant::now();
    while page.next_timer_deadline().is_some() && start.elapsed() < Duration::from_secs(5) {
        page.poll_timer(&mut doc, &mut forms);
    }
    let checked = page.console_eval(&mut doc, &mut forms, "var got=[kept.n,map.values().next().value.v,map.keys().next().value.k,weak.get(key).w,closure(),settled,heard,aborted,generator.next().value,bound(),seen,late].join();
        if(got!=='1,2,1,3,4,6,8,8,8,10,11,11')throw got;");
    assert_eq!(checked.errors, 0, "{}", page.report());
}

#[test]
fn a_collection_between_jobs_leaves_the_next_job_its_steps() {
    let mut runtime = Runtime::new();
    runtime.begin_job();
    runtime.execute("var kept={a:[1,2,3]};for(var i=0;i<20000;i++){var dropped={i:i};}dropped=null;0;", &mut NoHost).unwrap();
    let occupied = |runtime: &Runtime| runtime.objects.len() - runtime.free_objects.len();
    let (before, slots) = (occupied(&runtime), runtime.objects.len());
    runtime.begin_job();
    runtime.collect_dropped_objects_between_jobs();
    assert_eq!(runtime.job_usage(), (0, 0, 0));
    let after = occupied(&runtime);
    assert!(before - after > 19_000 && runtime.objects.len() == slots, "{before} {after}");
    // Without growth the next jobs do not collect again.
    let passes = runtime.free_objects.len();
    runtime.execute("var again={b:1};again=null;0;", &mut NoHost).unwrap();
    let free = runtime.free_objects.len();
    assert!(free < passes);
    runtime.begin_job();
    runtime.collect_dropped_objects_between_jobs();
    assert_eq!(runtime.free_objects.len(), free);
    assert_eq!(runtime.execute("kept.a.length;", &mut NoHost).unwrap().to_number(), 3.0);
}

#[test]
fn a_running_script_is_not_collected_as_if_it_had_ended() {
    let mut runtime = Runtime::new();
    runtime.begin_job();
    runtime.execute("for(var i=0;i<20000;i++){var dropped={i:i};}0;", &mut NoHost).unwrap();
    let free = runtime.free_objects.len();
    let marker = runtime.inhibit_transient_collection();
    runtime.collect_dropped_objects_between_jobs();
    runtime.restore_transient_marker(marker);
    runtime.call_depth = 1;
    runtime.collect_dropped_objects_between_jobs();
    runtime.call_depth = 0;
    assert_eq!(runtime.free_objects.len(), free);
    runtime.collect_dropped_objects_between_jobs();
    assert!(runtime.free_objects.len() > free + 19_000);
}

#[test]
fn interfaces_survive_a_collection_while_they_are_set_up() {
    run_page_with_constant_collection(r#"
var done='no end';
function chain(name,parent){
    var type=globalThis[name];
    if(typeof type!=='function')throw name+': '+typeof type;
    if(type.prototype.constructor!==type)throw name+' constructor';
    if(parent&&!globalThis[parent].prototype.isPrototypeOf(type.prototype))throw name+' parent';
}
[['EventTarget'],['Node','EventTarget'],['Element','Node'],['HTMLElement','Element'],['Document','Node'],['DOMImplementation'],
 ['DOMParser'],['History'],['AbortController'],['AbortSignal','EventTarget'],['MediaQueryList','EventTarget'],['MessageChannel'],
 ['MessagePort','EventTarget'],['MessageEvent','Event'],['BroadcastChannel','EventTarget'],['Event'],['CustomEvent','Event'],
 ['UIEvent','Event'],['MouseEvent','UIEvent'],['WheelEvent','MouseEvent'],['KeyboardEvent','UIEvent'],['FocusEvent','UIEvent'],
 ['ProgressEvent','Event'],['ErrorEvent','Event'],['AnimationEvent','Event'],['SubmitEvent','Event'],['FormDataEvent','Event'],
 ['MediaQueryListEvent','Event'],['PromiseRejectionEvent','Event'],['ToggleEvent','Event'],['XMLHttpRequestEventTarget','EventTarget'],
 ['XMLHttpRequestUpload','XMLHttpRequestEventTarget'],['XMLHttpRequest','XMLHttpRequestEventTarget'],['TreeWalker'],['NodeIterator'],
 ['AbstractRange'],['Range','AbstractRange'],['StaticRange','AbstractRange'],['MutationObserver'],['HTMLMediaElement','HTMLElement'],
 ['HTMLVideoElement','HTMLMediaElement'],['HTMLAudioElement','HTMLMediaElement'],['FontFaceSet','EventTarget'],['FileReader','EventTarget']
].forEach(function(entry){chain(entry[0],entry[1]);});
var event=new CustomEvent('made',{detail:{list:[1,{deep:2}]}});
if(event.detail.list[1].deep!==2||event.type!=='made')throw 'event';
if(new MouseEvent('click',{clientX:4}).clientX!==4)throw 'mouse';
var seen=0;document.addEventListener('made',function(e){seen=e.detail.list[0];});document.dispatchEvent(event);
if(seen!==1)throw 'listener';
done=true;
"#);
}

#[test]
fn functions_and_their_objects_survive_a_collection_while_they_are_made() {
    run_page_with_constant_collection(r#"
var done='no end';
function counter(start){var box={n:start};return {next:function(){return ++box.n;},peer:()=>box};}
var kept=[];for(var i=0;i<5;i++)kept.push(counter(i*10));
kept.forEach(function(c,i){if(c.next()!==i*10+1||c.peer().n!==i*10+1||c.next.prototype.constructor!==c.next)throw 'closure '+i;});
function Shape(size){this.size=size;}Shape.prototype={area:function(){return this.size*this.size;}};
var shapes=[1,2,3].map(function(n){return new Shape(n);});
if(shapes[2].area()!==9||Object.getPrototypeOf(shapes[0])!==Shape.prototype)throw 'shape';
function Other(){}Other.prototype={made:function(){return 'fresh';}};
var fresh=Reflect.construct(Shape,[4],Other);
if(fresh.size!==4||fresh.made()!=='fresh')throw 'other target';
function* steps(){yield {a:1};yield {a:2};}
if(Array.from(steps()).map(function(s){return s.a;}).join()!=='1,2')throw 'generator';
var pair=Proxy.revocable({inner:{v:5}},{get:function(t,k){return t[k];}});
if(pair.proxy.inner.v!==5)throw 'proxy';pair.revoke();
var revoked=false;try{pair.proxy.inner;}catch(e){revoked=e instanceof TypeError;}if(!revoked)throw 'revoked';
(async function(){var value=await {then:function(f){f({z:3});}};return value;})().then(function(v){done=v.z===3;});
"#);
}

#[test]
fn keys_survive_a_collection_while_they_are_made_and_exported() {
    let location = crate::navigation::address("https://keys.test/", &crate::navigation::Location::home()).unwrap();
    run_page_at_with_constant_collection(Some(&location), r#"
var done='no end',usages=['sign','verify'];
crypto.subtle.importKey('raw',new Uint8Array([1,2,3,4]),{name:'HMAC',hash:'SHA-256'},true,usages).then(function(key){
    if(!(key instanceof CryptoKey)||key.algorithm.name!=='HMAC'||key.algorithm.hash.name!=='SHA-256'||key.algorithm.length!==32)throw 'algorithm';
    if(key.usages.join()!=='sign,verify')throw 'usages';
    return Promise.all([crypto.subtle.exportKey('raw',key),crypto.subtle.exportKey('jwk',key)]);
}).then(function(out){
    if(new Uint8Array(out[0]).join()!=='1,2,3,4')throw 'raw';
    if(out[1].kty!=='oct'||out[1].k!=='AQIDBA'||out[1].key_ops.join()!=='sign,verify'||out[1].ext!==true)throw 'jwk';
    return crypto.subtle.importKey('raw',new Uint8Array(3),{name:'AES-GCM'},true,['encrypt']);
}).then(function(){done='accepted';},function(error){done=error instanceof DOMException&&error.name==='DataError'?true:error;});"#);
}

#[test]
fn an_object_that_only_its_reader_holds_survives_the_first_use_of_its_method() {
    let mut runtime = Runtime::for_test();
    let owner = runtime.new_object(None).unwrap();
    for name in ["first", "second"] { runtime.deferred_native_method(owner, name, Builtin::IsNaN).unwrap(); }
    let functions = with_constant_collection(|| ["first", "second"].map(|name| runtime.own_property(owner, name).unwrap()));
    assert!(matches!(functions, [Value::Function(first), Value::Function(second)] if first != second));
}

#[test]
fn native_objects_take_the_place_of_dropped_ones_at_the_limit() {
    let mut runtime = Runtime::for_capacity_test();
    runtime.execute("var target={n:3},handler={};for(var i=0;i<20;i++){var dropped={i:i};}dropped=null;0;", &mut NoHost).unwrap();
    runtime.fill_object_slots(0);
    let full = runtime.execute("Proxy.revocable(target,handler);", &mut NoHost).unwrap_err();
    assert!(full.contains("Object identity limit reached"), "{full}");
    // The same call has room once objects are dropped, without a longer heap.
    let [target, handler] = ["target", "handler"].map(|name| runtime.binding_value(runtime.global_environment, name).unwrap());
    runtime.limits.heap.objects += 20;
    for _ in 0..20 { runtime.new_object(None).unwrap(); }
    runtime.begin_job();
    assert!(runtime.free_objects.is_empty() && runtime.objects.len() == runtime.limits.heap.objects);
    let pair = runtime.new_revocable_proxy(&[target, handler]).unwrap();
    runtime.define_global("pair", pair).unwrap();
    runtime.execute("if(pair.proxy.n!==3)throw 'proxy';0;", &mut NoHost).unwrap();
}
