//! Work of the engine on objects that only its caller holds, with a collection
//! before every new object. Scripts reach most of these places from a native
//! call, which still keeps the collector away, so the tests call them directly.
use super::function_reachability::Edge;
use super::script_heap_tests::with_constant_collection;
use super::*;

struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected native read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected native write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected native call") }
}

/// The value of an expression, held by nothing but the test.
fn unheld(runtime: &mut Runtime, source: &str) -> Value {
    let value = runtime.execute(source, &mut NoHost).unwrap();
    runtime.exported_object_roots.clear();
    runtime.exported_function_roots.clear();
    value
}

fn check(runtime: &mut Runtime, made: Value, source: &str) {
    runtime.define_global("made", made).unwrap();
    runtime.begin_job();
    runtime.execute(source, &mut NoHost).unwrap();
    assert!(runtime.transient_registration_is_empty());
}

#[test]
fn a_revocable_proxy_keeps_its_target_and_handler() {
    let mut runtime = Runtime::for_test();
    let target = unheld(&mut runtime, "({n:3});");
    let handler = unheld_second(&mut runtime, &target, "({get:function(t,k){return k==='twice'?t.n*2:t[k];}});");
    let pair = with_constant_collection(|| runtime.new_revocable_proxy(&[target, handler])).unwrap();
    check(&mut runtime, pair, "if(made.proxy.n!==3||made.proxy.twice!==6)throw 'proxy';
        made.revoke();var caught;try{made.proxy.n;}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'revoke';0;");
}

/// The same while `first` stays as it is.
fn unheld_second(runtime: &mut Runtime, first: &Value, source: &str) -> Value {
    let marker = runtime.root_marker();
    runtime.push_transient_value(first).unwrap();
    let value = unheld(runtime, source);
    runtime.restore_root_marker(marker);
    value
}

#[test]
fn a_new_function_keeps_its_scope_and_its_this() {
    new_function_keeps_its_scope_and_its_this("(()=>this.n+local.n);", "if(made()!==9)throw 'scope or this';0;");
}

/// The first async function makes the intrinsics of its kind before anything
/// refers to its scope.
#[test]
fn the_first_async_function_keeps_its_scope_and_its_this() {
    new_function_keeps_its_scope_and_its_this("(async()=>{if(this.n+local.n!==9)throw 'scope or this';seen=true;});",
        "var seen=false;made();if(!seen)throw 'not run';0;");
}

fn new_function_keeps_its_scope_and_its_this(source: &str, use_of_it: &str) {
    let mut runtime = Runtime::for_test();
    let program = runtime.register_program(source, false).unwrap();
    let StmtKind::Expr(expression) = program.stmts[program.body[0]].kind else { unreachable!() };
    let ExprKind::Function(template) = program.exprs[expression].kind else { unreachable!() };
    let scope = runtime.new_environment(runtime.global_environment, true).unwrap();
    runtime.environment_mut(scope).captured = true;
    let marker = runtime.root_marker();
    runtime.push_transient_root(Edge::Environment(scope)).unwrap();
    let local = unheld(&mut runtime, "({n:4});");
    runtime.put_binding(scope, "local".into(), Some(local), Declaration::Var, false).unwrap();
    let this = unheld(&mut runtime, "({n:5});");
    runtime.restore_root_marker(marker);
    let function = with_constant_collection(|| runtime.make_function(&program, template, scope, &this)).unwrap();
    check(&mut runtime, function, use_of_it);
}

#[test]
fn a_receiver_keeps_the_prototype_of_its_constructor() {
    let mut runtime = Runtime::for_test();
    let Value::Function(constructor) = unheld(&mut runtime, "var holder={};holder.make=function(){};holder.make.prototype={kind:'own'};var made=holder.make;made=holder.make=null;
        holder.make=function(){};holder.make.prototype={kind:'kept only by the constructor'};var last=holder.make;holder=null;
        var give=last;last=null;(function(){var value=give;give=null;return value;})();") else { panic!("no function") };
    let receiver = with_constant_collection(|| runtime.script_constructor_receiver(constructor, &mut NoHost)).unwrap();
    check(&mut runtime, Value::Object(receiver), "if(made.kind!=='kept only by the constructor')throw made.kind;0;");
}

#[test]
fn a_receiver_keeps_a_prototype_that_a_getter_gives() {
    let mut runtime = Runtime::for_test();
    let Value::Function(constructor) = unheld(&mut runtime, "var bound=function(){}.bind(null),stash={kind:'given away'};
        Object.defineProperty(bound,'prototype',{get:function(){var given=stash;stash=null;return given;}});bound;") else { panic!("no function") };
    let receiver = with_constant_collection(|| runtime.script_constructor_receiver(constructor, &mut NoHost)).unwrap();
    check(&mut runtime, Value::Object(receiver), "if(made.kind!=='given away')throw made.kind;0;");
}

#[test]
fn a_second_realm_keeps_its_intrinsics_while_it_is_made() {
    let mut runtime = Runtime::for_capacity_test();
    let realm = with_constant_collection(|| runtime.allocate_intrinsic_realm()).unwrap();
    let object = runtime.with_intrinsic_realm(Some(realm), |runtime| {
        runtime.execute("Array.from(new Map([[1,{k:2}]]).values()).concat([async function(){},function*(){}]);", &mut NoHost).map_err(Fault::new)
    }).unwrap();
    check(&mut runtime, object, "if(made instanceof Array||made.length!==3||made[0].k!==2||typeof made[1]!=='function'||made[2]().next().done!==true)throw 'realm';0;");
}

#[test]
fn an_error_that_leaves_its_realm_is_kept() {
    let mut runtime = Runtime::for_capacity_test();
    let realm = runtime.allocate_intrinsic_realm().unwrap();
    let error = with_constant_collection(|| runtime.with_intrinsic_realm(Some(realm),
        |_| Err::<(), _>(Fault::exception("RangeError", "crossed")))).unwrap_err();
    let Some(Exception::Value(value)) = error.exception.as_deref() else { panic!("no error object") };
    check(&mut runtime, value.clone(), "if(made instanceof Error||made.name!=='RangeError'||made.message!=='crossed')throw 'error';0;");
}

#[test]
fn intrinsics_made_on_first_use_are_kept() {
    let mut runtime = Runtime::for_test();
    let (from_async, generator) = with_constant_collection(||
        (runtime.async_function_prototype().unwrap(), runtime.generator_function_prototype().unwrap()));
    check(&mut runtime, Value::Object(from_async), "async function one(){}if(Object.getPrototypeOf(one)!==made||made.constructor.name!=='AsyncFunction')throw 'async';0;");
    check(&mut runtime, Value::Object(generator), "function* two(){yield 1;}if(Object.getPrototypeOf(two)!==made||two().next().value!==1)throw 'generator';0;");
}

#[test]
fn methods_of_a_native_object_are_kept() {
    let mut runtime = Runtime::for_test();
    let method = runtime.native_function(Builtin::IsNaN, "probe").unwrap();
    with_constant_collection(|| runtime.bind_host_object(77, &[("first", method.clone()), ("second", method.clone())])).unwrap();
    let object = runtime.host_objects[&77];
    check(&mut runtime, Value::Object(object), "if(made.first!==made.second||!made.first(NaN))throw 'methods';0;");
}

#[test]
fn a_key_that_only_its_reader_holds_is_exported() {
    let mut runtime = Runtime::for_test();
    runtime.browser_global = Some((5, 0));
    runtime.set_crypto_key_interface(5, true).unwrap();
    for (name, algorithm, usages, alg, ops) in [
        ("HMAC", "{name:'HMAC',hash:'SHA-256'}", "['sign','verify']", "HS256", "sign,verify"),
        ("AES-GCM", "{name:'AES-GCM'}", "['encrypt','decrypt']", "A128GCM", "encrypt,decrypt"),
    ] {
        for format in ["raw", "jwk"] {
            let Value::Object(list) = unheld(&mut runtime, &format!("['raw',new Uint8Array([1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16]),{algorithm},true,{usages}];")) else { panic!("no list") };
            let args: Vec<_> = (0..5).map(|index| runtime.own_property(list, &index.to_string()).unwrap()).collect();
            let promise = runtime.crypto_subtle_hmac("importKey", &args, &mut NoHost).unwrap();
            let key = result_of(&mut runtime, promise);
            let exported = with_constant_collection(|| runtime.crypto_subtle_hmac("exportKey", &[Value::String(format.into()), key], &mut NoHost)).unwrap();
            let exported = result_of(&mut runtime, exported);
            let expected = if format == "raw" { "new Uint8Array(made).join()!=='1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16'".to_owned() }
                else { format!("made.k!=='AQIDBAUGBwgJCgsMDQ4PEA'||made.alg!=='{alg}'||made.key_ops.join()!=='{ops}'||made.ext!==true") };
            check(&mut runtime, exported, &format!("if({expected})throw '{name} {format}';0;"));
        }
    }
    let Value::Object(list) = unheld(&mut runtime, "['raw',new Uint8Array([1,2]),{name:'HMAC',hash:'SHA-256'},false,['sign']];") else { panic!("no list") };
    let args: Vec<_> = (0..5).map(|index| runtime.own_property(list, &index.to_string()).unwrap()).collect();
    let promise = runtime.crypto_subtle_hmac("importKey", &args, &mut NoHost).unwrap();
    let key = result_of(&mut runtime, promise);
    let refused = with_constant_collection(|| runtime.crypto_subtle_hmac("exportKey", &[Value::String("raw".into()), key], &mut NoHost)).unwrap();
    check(&mut runtime, refused, "var error;made.catch(function(reason){error=reason;});0;");
    assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
    runtime.execute("if(error.name!=='InvalidAccessError'||error.message!=='HMAC key is not extractable.')throw error;0;", &mut NoHost).unwrap();
}

/// The value of a promise that is fulfilled. Nothing holds the value after that.
fn result_of(runtime: &mut Runtime, promise: Value) -> Value {
    runtime.define_global("promise", promise).unwrap();
    runtime.execute("var got=promise.then(function(value){got=value;});0;", &mut NoHost).unwrap();
    assert!(runtime.microtask_checkpoint(&mut NoHost).unwrap().is_empty());
    unheld(runtime, "(function(){var value=got;got=promise=null;return value;})();")
}
