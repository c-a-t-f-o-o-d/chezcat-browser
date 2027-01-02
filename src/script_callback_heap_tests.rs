//! Functions of the page that native code calls create more objects than the
//! heap can hold at one time, and drop them.
use super::script_heap_tests::with_constant_collection;
use super::*;

struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected native read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected native write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected native call") }
}

/// Room for 300 objects beside those of the runtime and of `before`.
fn crowded(before: &str, source: &str) -> Result<(), String> {
    let mut runtime = Runtime::for_test();
    runtime.execute("function drop(n){for(var i=0;i<n;i++){var o={n:i};}return n;}0;", &mut NoHost).unwrap();
    runtime.execute(before, &mut NoHost).unwrap();
    runtime.limits.heap.objects = runtime.objects.len() + 300;
    runtime.begin_job();
    runtime.steps = 50_000_000;
    let result = runtime.execute(source, &mut NoHost);
    assert!(runtime.transient_registration_is_empty(), "{source}");
    result.map(|_| ()).map_err(|error| format!("{source}: {error}"))
}

#[test]
fn functions_that_native_code_calls_free_what_they_drop() {
    let failed: Vec<String> = [
        "[3,1,2].sort(function(a,b){drop(500);return a-b;});0;",
        "if('abc'.replace(/b/,function(){return drop(500);})!=='a500c')throw 'replace';0;",
        "if([1,2].reduce(function(a,b){drop(500);return a+b;})!==3)throw 'reduce';0;",
        "if(!Array.from({length:2},function(){return drop(500);}).length)throw 'from';0;",
        "if(JSON.parse('[1]',function(k,v){drop(500);return v;})[0]!==1)throw 'parse';0;",
        "if(JSON.stringify({toJSON:function(){return drop(500);}})!=='500')throw 'stringify';0;",
        "if(String({toString:function(){drop(500);return 'x';}})!=='x')throw 'string';0;",
        "if(+{valueOf:function(){return drop(500);}}!==500)throw 'number';0;",
        "if(({get x(){return drop(500);}}).x!==500)throw 'getter';0;",
        "({set x(v){drop(v);}}).x=500;0;",
        "function F(){drop(500);}new F();0;",
        "class A{constructor(){drop(500);}}class B extends A{}new B();0;",
        "function* g(){yield drop(500);}for(var v of g()){if(v!==500)throw 'yield';}0;",
        "if(Reflect.apply(drop,null,[500])!==500)throw 'apply';0;",
        "if(new Map([[1,2]]).forEach(function(){drop(500);}))throw 'map';0;",
        "if(new Proxy({},{get:function(){return drop(500);}}).x!==500)throw 'proxy';0;",
        "if(`${{toString(){return ''+drop(500);}}}`!=='500')throw 'template';0;",
        "if([{toString:function(){for(var i=0;i<500;i++){var o={n:i};}return i;}}].join()!=='500')throw 'join';0;",
        "if([1,2,3].find(function(v){drop(500);return v===3;})!==3)throw 'find';0;",
    ].iter().filter_map(|source| crowded("0;", source).err()).collect();
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn bodies_that_native_code_runs_free_what_they_drop() {
    let failed: Vec<String> = [
        "function* g(){for(var i=0;i<500;i++){var o={n:i};}yield i;}if(g().next().value!==500)throw 'next';0;",
        "function* g(){for(var i=0;i<500;i++){var o={n:i};}yield i;}for(var v of g());if(v!==500)throw 'of';0;",
        "var end=0;function* g(){try{yield 1;}finally{for(var i=0;i<500;i++){var o={n:i};}end=i;}}for(var v of g())break;if(end!==500)throw 'close';0;",
        "function f(a=drop(500)){return a;}if([1].map(function(){return f();})[0]!==500)throw 'default';0;",
        "var {a=drop(500)}={};if(a!==500)throw 'pattern';0;",
    ].iter().filter_map(|source| crowded("0;", source).err()).collect();
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn many_calls_of_one_native_free_what_earlier_ones_dropped() {
    let list = "var list=[];for(var k=0;k<500;k++)list[k]=k%7;function one(v){var o={n:v};return o.n;}0;";
    let failed: Vec<String> = [
        "list.forEach(one);0;", "list.map(one);0;", "list.filter(one);0;", "if(list.some(function(v){return one(v)>9;}))throw 'some';0;",
        "if(!list.every(function(v){return one(v)<9;}))throw 'every';0;", "list.find(function(v){return one(v)>9;});0;",
        "list.findIndex(function(v){return one(v)>9;});0;", "list.findLast(function(v){return one(v)>9;});0;",
        "list.reduce(function(a,v){return a+one(v);},0);0;", "list.reduceRight(function(a,v){return a+one(v);},0);0;",
        "list.sort(function(a,b){return one(a)-one(b);});0;", "list.flatMap(one);0;", "Array.from(list,one);0;",
        "new Set(list.concat([])).forEach(one);0;", "JSON.stringify(list,function(k,v){one(1);return v;});0;",
        "'x'.repeat(500).replace(/x/g,function(){return one(1);});0;",
        "function* g(){for(var i=0;i<500;i++)yield one(i);}for(var v of g());0;",
        "for(var v of list)one(v);0;", "for(var v of list){var o={n:v};}0;",
    ].iter().filter_map(|source| crowded(list, source).err()).collect();
    assert!(failed.is_empty(), "{failed:#?}");
}

/// Every new object causes a collection, and the functions take away what the
/// native code around them still works with.
#[test]
fn what_native_code_holds_outlives_the_functions_that_it_calls() {
    let failed: Vec<String> = [
        "var a=[{n:3},{n:1},{n:2}];a.sort(function(x,y){a.length=0;junk();return x.n-y.n;});if(a.map(function(o){return o.n;}).join()!=='1,2,3')throw a.length;",
        "var a=[{n:3},{n:1}],b=a.toSorted(function(x,y){a.length=0;junk();return x.n-y.n;});if(b[0].n+b[1].n!==4)throw 'toSorted';",
        "var a=[{n:1},{n:2}],b=a.map(function(o,i){a[0]=a[1]=null;junk();return {m:i};});if(b[0].m!==0||b[1].m!==1)throw 'map';",
        "var a={length:2,0:{n:1},1:{n:2}},b=Array.prototype.map.call(a,function(o,i){a[0]=a[1]=null;junk();return {m:i};});if(b[0].m!==0||b[1].m!==1)throw 'map of a list';",
        "var a={length:2,0:{n:1},1:{n:2}},b=Array.prototype.filter.call(a,function(o,i){a[i]=null;junk();return true;});if(b[0].n!==1||b[1].n!==2)throw 'filter of a list';",
        "var a={length:3,0:{n:3},1:{n:1},2:{n:2}};Array.prototype.sort.call(a,function(x,y){delete a[0];delete a[1];delete a[2];junk();return x.n-y.n;});if(a[0].n!==1||a[2].n!==3)throw 'sort of a list';",
        "var a=[{n:1},{n:2}],b=a.filter(function(o,i){a[i]=null;junk();return true;});if(b[0].n!==1||b[1].n!==2)throw 'filter';",
        "var a=[{n:1},{n:2}];if(a.find(function(o,i){a[i]=null;junk();return i===1;}).n!==2)throw 'find';",
        "if([1,2,3].reduce(function(o,v){junk();return {n:o.n+v};},{n:0}).n!==6)throw 'reduce';",
        "if([1,2].flatMap(function(v){junk();return [{n:v},{n:v}];}).reduce(function(s,o){return s+o.n;},0)!==6)throw 'flatMap';",
        "var b=Array.from({length:3},function(_,i){junk();return {n:i};});if(b[0].n+b[1].n+b[2].n!==3)throw 'from a length';",
        "var b=Array.from(new Set([{n:1},{n:2}]),function(o){junk();return {n:o.n};});if(b[0].n!==1||b[1].n!==2)throw 'from a set';",
        "function C(){}var b=Array.from.call(C,{length:2},function(_,i){junk();return {n:i};});if(!(b instanceof C)||b[1].n!==1)throw 'from a constructor';",
        "var a=[{n:1},{n:2}];Object.defineProperty(a,1,{get:function(){a[0]=null;junk();return {n:5};}});var b=a.concat([{n:3}]);if(b[0].n!==1||b[1].n!==5||b[2].n!==3)throw 'concat';",
        "var s=new Set([{n:1},{n:2}]),t=0;s.forEach(function(o){s.delete(o);junk();t+=o.n;});if(t!==3)throw 'set';",
        "var p={x:{y:{z:{n:1}}},w:{n:2}};if(JSON.stringify(p,function(k,v){if(k==='z')p.x=null;junk();return v;})!=='{\"x\":{\"y\":{\"z\":{\"n\":1}}},\"w\":{\"n\":2}}')throw 'stringify';",
        "var t=JSON.stringify([1,2],function(k,v){junk();return k===''?[{a:[3]},{a:[4]}]:v;});if(t!=='[{\"a\":[3]},{\"a\":[4]}]')throw t;",
        "var o=JSON.parse('{\"a\":{\"b\":[1,2]},\"c\":3}',function(k,v){junk();return Array.isArray(v)?{list:v}:v;});if(o.a.b.list[1]!==2||o.c!==3)throw 'parse';",
        "if('aXbX'.replace(/(?<x>X)/g,function(){var g=arguments[arguments.length-1];junk();return g.x+'!';})!=='aX!bX!')throw 'replace';",
        "if(Math.max({valueOf:function(){junk();return 1;}},{valueOf:function(){junk();return 2;}})!==2)throw 'max';",
        "var f=function(a,b){return a.n+b.n;},l={length:2,get 0(){junk();return {n:1};},get 1(){junk();return {n:2};}};if(f.apply(null,l)!==3)throw 'apply';",
        "function keep(o){var h={};h.f=()=>o.n;var f=h.f;h.f=0;return f;}var n=0;
            new Map([{get 0(){return keep({n:1});},get 1(){junk();keep(0);return 2;}}]).forEach(function(v,k){n=k()+v;});if(n!==3)throw 'function of an entry';",
        "function keep(o){var h={};h.f=()=>o.n;var f=h.f;h.f=0;return f;}var w=new WeakMap(),n=0;
            new Map([{get 0(){var f=keep({n:1});w.set(f,{n:5});return f;},get 1(){junk();return 0;}}]).forEach(function(v,k){n=w.get(k).n;});
            if(n!==5)throw 'weak key of an entry';",
        "var l={length:2,get 0(){var w=new WeakMap();w.set(document,{n:5});return w;},get 1(){junk();return 0;}},document={};
            if((function(w){return w.get(document).n;}).apply(null,l)!==5)throw 'weak map of apply';",
        "var w=new WeakMap(),l={length:2,get 0(){var p=new Proxy({n:3},{});w.set(p,{n:5});return p;},get 1(){junk();return 0;}};
            if((function(p){return w.get(p).n+p.n;}).apply(null,l)!==8)throw 'proxy of apply';",
        "String.prototype[Symbol.iterator]=undefined;if(Array.from('ab',function(c){junk();return c;}).join()!=='a,b')throw 'from a boxed text';",
        "var m=new Map({[Symbol.iterator]:function(){var i=0;return {next:function(){junk();return {done:i===2,value:[i++,{n:i}]};}};}});if(m.get(0).n!==1||m.get(1).n!==2)throw 'entries';",
        "function* g(){var o={n:1};try{junk();yield o;junk();return {n:2};}finally{junk();}}var i=g(),x=i.next().value;junk();var y=i.next().value;if(x.n!==1||y.n!==2)throw 'generator';",
        "function* g(){try{yield 1;}finally{junk();}}var i=g();i.next();if(i.return({n:7}).value.n!==7)throw 'return';",
        "function* g(){try{yield 1;}finally{junk();}}var i=g();i.next();try{i.throw({n:8});throw 0;}catch(e){if(e.n!==8)throw 'throw';}",
        "function* g(){yield* (function*(){junk();yield {n:1};junk();yield {n:2};})();junk();}var i=g();if(i.next().value.n!==1||i.next().value.n!==2)throw 'delegate';",
        "function* g(){for(const o of [{n:1},{n:2}]){junk();yield o;}}var t=[...g()];if(t[0].n!==1||t[1].n!==2)throw 'spread';",
        "try{[1,2].map(function(){try{throw {n:9};}finally{junk();}});throw 0;}catch(e){if(e.n!==9)throw 'thrown';}",
        "var held;[1].forEach(function(){held=function(){return {n:4};};junk();});junk();if(held().n!==4)throw 'closure';",
        "class A{constructor(){junk();this.a={n:1};}}class B extends A{constructor(){super();junk();this.b={n:2};}}var b=Reflect.construct(B,[]);if(b.a.n+b.b.n!==3)throw 'class';",
        "var a=[[2],[1]].map(function(l){return l.sort(function(){return 0;}).map(function(n){junk();return {n:n};});});if(a[0][0].n+a[1][0].n!==3)throw 'nested';",
        "var o=new Proxy({},{get:function(t,k){junk();return {k:k};}});if(Reflect.get(o,'z').k!=='z')throw 'proxy';",
        "var o=Object.assign({},{get a(){junk();return {n:1};},get b(){junk();return {n:2};}});if(o.a.n+o.b.n!==3)throw 'assign';",
        "if([{toString:function(){junk();return 'a';}},[{toString:function(){junk();return 'b';}}]].join('-')!=='a-b')throw 'join';",
    ].iter().filter_map(|source| {
        let mut runtime = Runtime::for_test();
        runtime.execute("function junk(){for(var i=0;i<3;i++){var o={n:{m:i}};}}0;", &mut NoHost).unwrap();
        runtime.begin_job();
        runtime.steps = 50_000_000;
        let result = with_constant_collection(|| runtime.execute(&format!("{source}0;"), &mut NoHost));
        assert!(runtime.transient_registration_is_empty(), "{source}");
        if runtime.objects.had_stale_use() { return Some(format!("{source}: used a freed object, {result:?}", result = result.map(|value| value.to_text()))); }
        result.err().map(|error| format!("{source}: {error}"))
    }).collect();
    assert!(failed.is_empty(), "{failed:#?}");
}

/// Scopes, proxies and weak maps that nothing reaches stay, and still name
/// objects that are gone.
#[test]
fn what_was_unreachable_before_does_not_come_back() {
    let mut runtime = Runtime::for_test();
    runtime.begin_job();
    with_constant_collection(|| runtime.execute(
        "for(var i=0;i<3;i++){new Proxy({n:i},{});var w=new WeakMap();w.own={n:i};w.set({n:i},{n:i});w=null;}
         for(i=0;i<3;i++)(function(){var gone={n:i},holder={};holder.f=function(){return gone;};})();
         for(i=0;i<3;i++){var o={n:i};}
         if(String({toString:function(){for(var i=0;i<3;i++){var o={n:i};}return 'x';}})!=='x')throw 'text';0;", &mut NoHost)).unwrap();
}

/// The page drops something here that the engine keeps a note of.
#[test]
fn what_the_engine_remembers_may_be_gone() {
    for source in [
        "function tag(s,v){return s[0]+s.raw[1]+v;}function f(){return tag`a${7}b`;}if(f()+f()+f()!=='ab7ab7ab7')throw 'tag';",
        "var o={get tag(){return function(s){return s;};}};function f(){return o.tag`a`;}f();var x=f();if(f()!==x||!Object.isFrozen(x.raw))throw 'site';",
        "async function pass(v){return v;}var p=Promise.resolve(5);pass(p);pass(p);pass({then:function(done){done(1);}});",
        "async function pass(v){return ()=>v;}pass(1);pass({n:1}).then(function(f){if(f().n!==1)throw 'scope';});",
        "async function fail(v){null.x;}fail(1).catch(function(){});fail(2).catch(function(){});",
        "function outer(){return (async v=>(await 0,this.n+v)).call(0,1);}outer.call({n:1});(function(){var f=async v=>this.n+v;f(1);f({});return this.n;}).call({n:2});",
    ] {
        let mut runtime = Runtime::for_test();
        let result = with_constant_collection(|| {
            runtime.execute(source, &mut NoHost).map_err(|error| format!("{source}: {error}"))?;
            runtime.microtask_checkpoint(&mut NoHost).map_err(|error| format!("{source}: {error}"))
        });
        assert_eq!(result, Ok(Vec::new()), "{source}");
    }
}
