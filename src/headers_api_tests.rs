//! Original Headers protocol checks; no networking or site-success claim.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> {
        Err("Headers must not read hosts".into())
    }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> {
        Err("Headers must not write hosts".into())
    }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> {
        Err("Headers must not call hosts".into())
    }
}
fn succeeds(source: &str) {
    assert_eq!(
        Runtime::for_test()
            .execute(source, &mut NoHost)
            .unwrap()
            .to_text(),
        "ok"
    );
}
#[test]
fn fetch_headers_real_list_normalization_duplicates_and_cookie_values() {
    succeeds(
        r#"
var h=new Headers([['Z-Last',' \t last \r\n'],['x-Case','one'],['X-CASE','two'],['Set-Cookie','a=1'],['set-cookie','b=2']]);
if(h.get('X-case')!=='one, two'||h.get('none')!==null||!h.has('z-last')||h.get('set-cookie')!=='a=1, b=2')throw 'real list';
if(JSON.stringify(Array.from(h))!=='[["set-cookie","a=1"],["set-cookie","b=2"],["x-case","one, two"],["z-last","last"]]')throw 'sorted combined cookie entries';
if(h.getSetCookie().join('|')!=='a=1|b=2')throw 'separate cookies';h.set('SET-cookie','c=3');if(h.getSetCookie().join('|')!=='c=3')throw 'set replaces all cookies';
var copy=new Headers(h);h.delete('x-case');if(h.has('x-case')||copy.get('x-case')!=='one, two')throw 'copy independence';
if(Object.prototype.toString.call(h)!=='[object Headers]'||h[Symbol.iterator]!==h.entries||Headers.length!==0||Headers.prototype.append.length!==2)throw 'native interface';'ok';
"#,
    );
}
#[test]
fn fetch_headers_conversion_order_and_receiver_validation_precede_mutation() {
    succeeds(
        r#"
var h=new Headers(),calls='',key={toString:function(){calls+='k';return 'Bad Name';}},value={toString:function(){calls+='v';return 'value';}};
try{h.append(key,value);throw 'missing invalid name';}catch(e){if(!(e instanceof TypeError))throw e;}if(calls!=='kv'||Array.from(h).length!==0)throw 'Web IDL before validation';
for(var bad of [null,{},Object.create(Headers.prototype)]){calls='';try{Headers.prototype.append.call(bad,key,value);throw 'bad receiver';}catch(e){if(!(e instanceof TypeError))throw e;}if(calls!=='')throw 'brand before conversion';}
var marker={},same=false;try{h.append('x',{toString:function(){throw marker;}});}catch(e){same=e===marker;}if(!same||h.has('x'))throw 'conversion exception';
var late=0;try{new Headers([['bad name','bad'],['next',{toString:function(){late++;return 'next';}}]]);}catch(e){if(!(e instanceof TypeError))throw e;}if(late!==1)throw 'complete init conversion before validation';
h.append('x',{toString:function(){h.set('x','inside');return 'outside';}});if(h.get('x')!=='inside, outside')throw 'post-conversion native list';'ok';
"#,
    );
}
#[test]
fn fetch_headers_record_and_sequence_conversion_close_iterators_on_abrupt_completion() {
    succeeds(
        r#"
var closed=0,innerClosed=0,marker={},source={};source[Symbol.iterator]=function(){return {next:function(){return {done:false,value:{[Symbol.iterator]:function(){return {next:function(){return {done:false,value:{toString:function(){throw marker;}}};},return:function(){innerClosed++;return {};}};}}};},return:function(){closed++;return {};}};};
var same=false;try{new Headers(source);}catch(e){same=e===marker;}if(!same||closed!==1||innerClosed!==1)throw 'nested iterator close';
var count=0;try{new Headers([['x','one',{toString:function(){count++;return 'third';}}]]);}catch(e){if(!(e instanceof TypeError))throw e;}if(count!==1)throw 'whole pair converted';
var record={get Beta(){return ' two ';},alpha:'one'},h=new Headers(record);if(Array.from(h.keys()).join('|')!=='alpha|beta'||h.get('beta')!=='two')throw 'enumerable record';
for(var value of [null,17,true,'x']){var caught=false;try{new Headers(value);}catch(e){caught=e instanceof TypeError;}if(!caught)throw 'init object required';}
'Hidden';Object.defineProperty(record,'ignored',{value:Symbol(),enumerable:false});new Headers(record);record[Symbol('bad')]='value';var caught=false;try{new Headers(record);}catch(e){caught=e instanceof TypeError;}if(!caught)throw 'symbol record key';'ok';
"#,
    );
}
#[test]
fn fetch_headers_live_sorted_iterators_and_callbacks_see_native_mutations() {
    succeeds(
        r#"
var h=new Headers({b:'two',d:'four'}),i=h.entries();if(i.next().value.join('|')!=='b|two')throw 'first';h.set('a','one');if(i.next().value.join('|')!=='b|two')throw 'insertion before live cursor';h.delete('b');if(i.next().value!==undefined)throw 'live deletion';h.set('z','last');if(i.next().value.join('|')!=='z|last'||!i.next().done)throw 'new value after done';
var seen=[],ctx={};h=new Headers({a:'one'});h.forEach(function(value,key,owner){if(this!==ctx||owner!==h)throw 'callback args';seen.push(key+':'+value);if(key==='a')h.set('b','two');},ctx);if(seen.join('|')!=='a:one|b:two')throw 'live foreach';
var d=Object.getOwnPropertyDescriptor(Headers.prototype,'get');if(!d.enumerable||!d.configurable||!d.writable)throw 'real method descriptor';'ok';
"#,
    );
}
#[test]
fn fetch_headers_invalid_bytes_and_required_arguments_do_not_publish() {
    succeeds(
        r#"
var h=new Headers({x:'old'});for(var pair of [['bad name','v'],['','v'],['x','a\r\nb'],['x','a\0b'],['x','\u0100'],[Symbol('x'),'v'],['x',Symbol('v')]]){var caught=false;try{h.append(pair[0],pair[1]);}catch(e){caught=e instanceof TypeError;}if(!caught||h.get('x')!=='old')throw 'invalid append publication';}
for(var name of ['append','set','get','has','delete']){var caught=false;try{h[name]();}catch(e){caught=e instanceof TypeError;}if(!caught)throw 'required arguments';}
h.set('x','\u00ff\tvalue');if(h.get('x')!=='\u00ff\tvalue')throw 'ByteString not ASCII only';h.append('Cookie','private=value');if(h.get('cookie')!=='private=value')throw 'standalone headers no request capability';'ok';
"#,
    );
}

#[test]
fn fetch_headers_retained_failure_is_atomic_and_immutable_guard_is_real() {
    let mut runtime = Runtime::for_test();
    runtime
        .execute("var h=new Headers({x:'old'});", &mut NoHost)
        .unwrap();
    let value = runtime
        .binding_value(runtime.global_environment, "h")
        .unwrap();
    let Value::Object(id) = value else { panic!() };
    let before = runtime.value_bytes;
    let allowance = runtime.limits.heap.retained_values;
    runtime.limits.heap.retained_values = before + 16;
    let failure = runtime.call_described(
        super::super::engine_interface_tables::Described::operation("Headers", "append"),
        &[
            Value::String("x".into()),
            Value::String("replacement".repeat(80)),
        ],
        Value::Object(id),
        &mut NoHost,
    );
    assert!(failure.is_err());
    assert_eq!(runtime.value_bytes, before);
    runtime.limits.heap.retained_values = allowance;
    assert_eq!(
        runtime
            .execute(
                "if(h.get('x')!=='old')throw 'partial publication';'ok';",
                &mut NoHost
            )
            .unwrap()
            .to_text(),
        "ok"
    );
    if let Some(Data::List { guard, .. }) = &mut runtime.objects[id].headers {
        *guard = Guard::Immutable;
    }
    assert_eq!(runtime.execute("var called=0,caught=false;try{h.set('x',{toString:function(){called++;return 'new';}});}catch(e){caught=e instanceof TypeError;}if(!caught||called!==1||h.get('x')!=='old')throw 'immutable validates after conversion';'ok';",&mut NoHost).unwrap().to_text(),"ok");
}
#[test]
fn fetch_headers_large_values_follow_paid_storage_without_url_parameter_count_caps() {
    let mut runtime = Runtime::with_limits(crate::javascript::limits::BROWSER);
    assert_eq!(runtime.execute("var pairs=[];for(var i=0;i<1100;i++)pairs.push(['x-'+i,'v']);var h=new Headers(pairs);if(Array.from(h.keys()).length!==1100||h.get('x-1099')!=='v')throw 'real entries';'ok';",&mut NoHost).unwrap().to_text(),"ok");
}

/// Runs `source`, which adds to the list `out`, and returns that list.
fn transcript(source: &str) -> Vec<String> {
    let text = Runtime::for_test().execute(&format!(r#"
var out = [], order = '';
function seen(label, text) {{ return {{ toString: function () {{ order += label; if (text === undefined) throw new RangeError(label); return text; }} }}; }}
function outcome(run) {{ order = ''; var result; try {{ result = run(); }} catch (error) {{ result = error.name; }}
    out.push(order + ':' + (Array.isArray(result) ? '[' + result.join() + ']' : String(result))); }}
{source}
out.join('\n');"#), &mut NoHost).unwrap().to_text();
    text.split('\n').map(str::to_owned).collect()
}

#[test]
fn headers_members_convert_every_argument_once_and_in_order() {
    assert_eq!(transcript(r#"
var h = new Headers();
outcome(function () { return h.append(seen('n', 'X-A'), seen('v', '1'), seen('x', '2')); });
outcome(function () { return h.append(seen('n'), seen('v', '1')); });
outcome(function () { return h.set(seen('n', 'X-B'), seen('v')); });
outcome(function () { return h.set(seen('n', 'X-B')); });
outcome(function () { return h.set('\u0100', seen('v', '1')); });
outcome(function () { return h.set(seen('n', 'x'), '\u0100'); });
outcome(function () { return h.set(seen('n', 'x'), Symbol()); });
outcome(function () { return h.set('x', '\u00ff') || h.get('x') === '\u00ff'; });
outcome(function () { return h.get(seen('n', 'x-a')); });
outcome(function () { return h.get(null); });
outcome(function () { return h.has(undefined); });
outcome(function () { return h.get('a b'); });
outcome(function () { return h.delete(seen('n', 'X-A'), seen('v', '1')); });
outcome(function () { return h.has(); });
outcome(function () { return Array.from(h.keys()); });
"#), ["nv:undefined", "n:RangeError", "nv:RangeError", ":TypeError", ":TypeError", "n:TypeError", "n:TypeError", ":true", "n:1", ":null", ":false",
        ":TypeError", "n:undefined", ":TypeError", ":[x]"]);
}

#[test]
fn headers_members_check_the_receiver_before_the_arguments() {
    let names = "append delete get getSetCookie has set keys values entries forEach";
    let outcomes = transcript(&format!(r#"
'{names}'.split(' ').forEach(function (name) {{
    [undefined, null, {{}}, 'a', Headers, Headers.prototype, new Headers().keys()].forEach(function (receiver) {{
        outcome(function () {{ return Headers.prototype[name].call(receiver, seen('1', 'a'), seen('2', 'a')); }});
    }});
}});
outcome(function () {{ return new Headers().keys().next.call(new Headers()); }});
"#));
    assert_eq!(outcomes, vec![":TypeError"; 71]);
}

#[test]
fn headers_iteration_and_construction_stay_as_before() {
    assert_eq!(transcript(r#"
var h = new Headers([['b', '2'], ['a', '1'], ['set-cookie', 'x'], ['set-cookie', 'y']]), self = {}, all = [];
outcome(function () { return h.forEach(function (value, name, list) { all.push(name + value + (this === self) + (list === h)); }, self); });
out.push(all.join());
outcome(function () { return h.forEach(); });
outcome(function () { return h.forEach({}); });
outcome(function () { return h.forEach(function () { throw new RangeError(); }); });
outcome(function () { return h.getSetCookie(); });
outcome(function () { return Array.from(h.entries()).map(function (e) { return e.join('='); }); });
outcome(function () { return Array.from(h.values()); });
outcome(function () { return h[Symbol.iterator] === h.entries && Object.prototype.toString.call(h.keys()); });
outcome(function () { return Headers(); });
outcome(function () { return new h.get('a'); });
class More extends Headers { get(name) { return 'more ' + super.get(name); } }
outcome(function () { var m = new More({ q: 'r' }); return [m.get('q'), m instanceof Headers, Object.getPrototypeOf(m) === More.prototype]; });
outcome(function () { return Reflect.construct(Headers, [], Array) instanceof Array; });
outcome(function () { return [Headers.length, Headers.name, h.append.length, h.append.name, h.forEach.length, 'prototype' in h.append]; });
outcome(function () { return Object.getOwnPropertyNames(Headers.prototype); });
"#), [":undefined", "a1truetrue,b2truetrue,set-cookiextruetrue,set-cookieytruetrue", ":TypeError", ":TypeError", ":RangeError", ":[x,y]",
        ":[a=1,b=2,set-cookie=x,set-cookie=y]", ":[1,2,x,y]", ":[object Headers Iterator]", ":TypeError", ":TypeError", ":[more r,true,true]", ":true",
        ":[0,Headers,2,append,1,false]", ":[constructor,append,delete,get,getSetCookie,has,set,keys,values,entries,forEach]"]);
}

#[test]
fn cookie_reads_return_independent_arrays_even_when_empty() {
    succeeds(
        r#"
var h=new Headers(),empty=h.getSetCookie();
if(!Array.isArray(empty)||empty.length||empty===h.getSetCookie())throw 'empty';
h.append('Set-Cookie','a=1, x');h.append('Other','ignored');h.append('set-cookie','b=2');
var a=h.getSetCookie(),b=h.getSetCookie();
if(a===b||!Array.isArray(a)||Object.getPrototypeOf(a)!==Array.prototype)throw 'identity';
a[0]='changed';a.push('extra');b.length=0;
if(h.getSetCookie().join('|')!=='a=1, x|b=2'||h.get('set-cookie')!=='a=1, x, b=2')throw 'alias';
'ok';
"#,
    );
}

#[test]
fn header_get_preserves_empty_segments_literal_commas_and_byte_values() {
    succeeds(
        r#"
var h=new Headers([['X',''],['x','b,a'],['X',''],['x','\u00ff'],['Empty',' \t']]);
if(h.get('empty')!==''||h.get('missing')!==null)throw 'absent';
if(h.get('X')!==', b,a, , \u00ff')throw 'combined';
'ok';
"#,
    );
}

#[test]
fn header_has_observes_empty_values_and_mutations_during_name_conversion() {
    succeeds(
        r#"
var h=new Headers(),calls=0;
var key={toString:function(){calls++;if(calls===1)h.set('x','');else h.delete('x');return 'X';}};
if(!h.has(key)||calls!==1||!h.has('x')||h.get('x')!=='')throw 'inserted';
if(h.has(key)||calls!==2||h.has('x'))throw 'removed';
'ok';
"#,
    );
}

#[test]
fn header_reads_check_every_byte_of_the_converted_field_name() {
    for start in (0..256).step_by(32) {
        let source = format!(r#"
var h=new Headers([['keep','yes']]);
var allowed="!#$%&'*+-.^_`|~0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
function read(method,name,valid){{
    var result;
    try{{result=h[method](name);}}catch(e){{
        if(valid||!(e instanceof TypeError))throw e;
        return;
    }}
    if(!valid||result!==(method==='get'?null:false))throw method+' '+name;
}}
for(var i={start};i<{end};i++){{
    var c=String.fromCharCode(i),name='a'+c+'z',valid=allowed.indexOf(c)!==-1;
    read('get',name,valid);read('has',name,valid);
}}
read('get','',false);read('has','',false);
if(h.get('keep')!=='yes'||Array.from(h).length!==1)throw 'modified';
'ok';
"#, end = start + 32);
        succeeds(&source);
    }
}
