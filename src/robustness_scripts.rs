//! Script source as a robustness target: a changed script is read and run
//! in a new runtime, under the limits of the test profile.

use super::*;
use crate::javascript::{Host, Runtime, Value};

/// A page without a document: every native read, write and call is refused.
struct NoHost;

impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> {
        Err("No native reads".into())
    }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> {
        Err("No native writes".into())
    }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> {
        Err("No native calls".into())
    }
}

/// Scripts that need no document and run to their end.
static WRITTEN: &[&[u8]] = &[
    // Functions, closures and the statements of control.
    br##"function fib(n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); }
var counter = (function () { var n = 0; return function () { n += 1; return n; }; })();
counter(); counter();
var total = 0;
for (var i = 0; i < 10; i++) { if (i % 2 === 0) continue; total += fib(i); }
while (total > 100) { total -= 7; }
do { total++; } while (total < 3);
switch (total % 3) { case 0: total += 1; break; case 1: total += 2; break; default: total += 3; }
total;
"##,
    // Objects, arrays, strings and JSON.
    br##"var list = [3, 1, 2].map(function (v) { return v * 2; }).filter(function (v) { return v > 2; }).sort();
var text = list.join('-') + 'abc'.toUpperCase().slice(1) + String(12.5) + (255).toString(16);
var data = JSON.parse('{"a":[1,2,{"b":null}],"c":"d\\u0041"}');
var back = JSON.stringify({ list: list, text: text, deep: data.a[2], when: typeof data });
var keys = Object.keys(data).concat(Object.getOwnPropertyNames([]));
'x' in data; delete data.c; back.length + keys.length;
"##,
    // Classes, destructuring, spread, generators and the newer operators.
    br##"class Shape { constructor(name) { this.name = name; } get label() { return `shape ${this.name}`; } static of(n) { return new Shape(n); } area() { return 0; } }
class Box extends Shape { constructor() { super('box'); this.side = 2; } area() { return this.side ** 2; } }
const { name, ...rest } = { name: 'n', a: 1, b: 2 };
let [first, , third = 3, ...more] = [1, 2, undefined, 4, 5];
const add = (a, b = 1, ...c) => a + b + c.length;
function* count(n) { for (let i = 0; i < n; i++) yield i; }
let sum = 0; for (const v of count(4)) sum += v;
const label = Box.of?.('q')?.label ?? 'none';
sum + add(1) + add(...more) + new Box().area() + label.length + third;
"##,
    // Errors, labels and regular expressions.
    br##"var seen = [];
try { null.x; } catch (e) { seen.push(e instanceof TypeError); } finally { seen.push('f'); }
try { throw new RangeError('r'); } catch ({ message }) { seen.push(message); }
outer: for (var i = 0; i < 3; i++) { for (var j = 0; j < 3; j++) { if (j === 1) continue outer; if (i === 2) break outer; } }
var found = /(\d+)-(?<word>[a-z]+)\b/gi.exec('12-ab 34-cd');
var changed = 'a1b22c'.replace(/\d+/g, function (m) { return '<' + m.length + '>'; });
seen.length + found[1].length + found.groups.word.length + changed.split('<').length + (void 0 === undefined ? 1 : 0);
"##,
    // Collections, promises, symbols, typed arrays and numbers.
    br##"var map = new Map([[1, 'a'], [2, 'b']]); var set = new Set([1, 1, 2]);
var weak = new WeakMap(); var key = {}; weak.set(key, Symbol('s'));
var bytes = new Uint8Array([1, 2, 300]); var view = new DataView(bytes.buffer);
var out = [];
Promise.resolve(1).then(function (v) { out.push(v); return Promise.reject(new Error('no')); }).catch(function (e) { out.push(e.message); });
async function later() { var v = await 2; return v + 1; }
later().then(function (v) { out.push(v); });
var big = 2n; var n = Math.max(0.1 + 0.2, parseInt('0x1f'), Number('1e3'), -0, NaN === NaN ? 1 : 0);
map.size + set.size + bytes[2] + view.getUint8(0) + n + (big > 1n ? 1 : 0) + new Date(0).getTime();
"##,
    // Prototypes, property descriptors, a proxy and the bit operators.
    br##"var base = { greet: function () { return 'hi ' + this.who; } };
var child = Object.create(base, { who: { value: 'c', enumerable: true } });
Object.defineProperty(child, 'twice', { get: function () { return this.who + this.who; } });
var proxy = new Proxy(child, { get: function (target, key, receiver) { return key === 'missing' ? 7 : Reflect.get(target, key, receiver); } });
var frozen = Object.freeze({ a: 1 }); var bound = base.greet.bind({ who: 'b' });
var args = (function () { return arguments.length; }).apply(null, [1, 2, 3]);
var comma = (1, 2, 3); var bits = (5 & 3) | (1 << 4) ^ (~2 >>> 28);
child.greet().length + child.twice.length + proxy.missing + bound().length + args + comma + bits + (Object.isFrozen(frozen) ? 1 : 0);
"##,
];

/// The written scripts, and the project's own page scripts, which stop at
/// their first use of the document.
static SEEDS: &[&[u8]] = &[
    WRITTEN[0],
    WRITTEN[1],
    WRITTEN[2],
    WRITTEN[3],
    WRITTEN[4],
    WRITTEN[5],
    include_bytes!("../pages/scripts/javascript-demo.js"),
    include_bytes!("../pages/scripts/binary-demo.js"),
    include_bytes!("../pages/scripts/game-demo.js"),
];

static TOKENS: &[&[u8]] = &[
    b"{",
    b"}",
    b"(",
    b")",
    b"[",
    b"]",
    b";",
    b",",
    b".",
    b"...",
    b"?.",
    b"??",
    b"=>",
    b"=",
    b"==",
    b"===",
    b"+",
    b"++",
    b"-",
    b"--",
    b"**",
    b">>>",
    b"&&=",
    b"/",
    b"/*",
    b"*/",
    b"//",
    b"<!--",
    b"`",
    b"${",
    b"'",
    b"\"",
    b"\\",
    b"\\u{10ffff}",
    b"\\u{110000}",
    b"\\ud800",
    b"\\0",
    b"\n",
    b"\xe2\x80\xa8",
    b"#",
    b"@",
    b"0",
    b"-0",
    b"1e999",
    b"0x",
    b"0b2",
    b"08",
    b"1_0",
    b"9007199254740993",
    b"1n",
    b".5",
    b"var ",
    b"let ",
    b"const ",
    b"function ",
    b"function* ",
    b"async ",
    b"await ",
    b"yield ",
    b"class ",
    b"extends ",
    b"super",
    b"static ",
    b"get ",
    b"set ",
    b"new ",
    b"delete ",
    b"typeof ",
    b"void ",
    b"in ",
    b"of ",
    b"instanceof ",
    b"return ",
    b"throw ",
    b"try ",
    b"catch ",
    b"finally ",
    b"if ",
    b"else ",
    b"for ",
    b"while ",
    b"do ",
    b"switch ",
    b"case ",
    b"default:",
    b"break ",
    b"continue ",
    b"with ",
    b"debugger;",
    b"'use strict';",
    b"this",
    b"null",
    b"undefined",
    b"arguments",
    b"eval(",
    b"import ",
    b"export ",
    b"new.target",
    b"__proto__",
    b"constructor",
    b"prototype",
    b"toString",
    b"valueOf",
    b"Symbol.iterator",
    b"Function(",
    b"/(?:)/",
    b"/(a*)*b/.test(",
    b"Array(",
    b".length",
    b".repeat(",
];

/// A new runtime. Its start has a time limit of its own and panics when the
/// machine delays it past that limit. That says nothing about the input, so
/// such a start is tried again; any other panic goes on to the driver.
fn runtime() -> Runtime {
    for _ in 0..8 {
        match std::panic::catch_unwind(Runtime::for_test) {
            Ok(runtime) => return runtime,
            Err(panic) => {
                let words = panic.downcast_ref::<String>().map(String::as_str).or_else(|| panic.downcast_ref::<&str>().copied());
                if !words.is_some_and(|words| words.contains("time limit")) {
                    std::panic::resume_unwind(panic);
                }
            }
        }
    }
    Runtime::for_test()
}

/// The result of a script in a new runtime without a document.
fn run(source: &str) -> (Runtime, Result<Value, String>) {
    let mut runtime = runtime();
    let result = runtime.execute(source, &mut NoHost);
    (runtime, result)
}

fn read(input: &[u8]) {
    let text = String::from_utf8_lossy(input);
    let (mut runtime, _) = run(&text);
    // The same text as the body of an event handler, in the runtime that the script left.
    let _ = runtime.compile_window_error_handler(&text);
}

fn target(name: &'static str, parse: fn(&[u8])) -> Target {
    Target {
        name,
        seeds: SEEDS,
        tokens: TOKENS,
        longest: 16 * 1024,
        // The runtime stops a script after one second by itself; this bound is for what does not stop.
        time: Duration::from_secs(30),
        hang: Duration::from_secs(300),
        memory: 256 << 20,
        parse,
    }
}

/// Planted in the test, not in the engine: a changed script that still runs
/// to its end counts as a defect.
fn read_and_refuse_scripts_that_run(input: &[u8]) {
    let known = SEEDS.contains(&input);
    assert!(known || run(&String::from_utf8_lossy(input)).1.is_err(), "a changed script ran to its end");
}

#[test]
fn every_script_seed_is_well_formed() {
    let refused: Vec<String> = WRITTEN
        .iter()
        .filter_map(|seed| run(std::str::from_utf8(seed).expect("every seed is text")).1.err())
        .collect();
    assert!(refused.is_empty(), "{refused:#?}");
    for seed in SEEDS {
        read(seed);
    }
}

#[test]
fn changed_scripts_do_not_break_the_script_engine() {
    let target = target("scripts", read);
    let count = inputs(800);
    let report = super::run(&target, seed(0x5c21), count);
    println!("{}", report.describe());
    assert!(report.failures.is_empty(), "{}", report.describe());
    assert_eq!(report.inputs, count);
}

#[test]
fn the_script_target_reaches_scripts_that_still_run() {
    let target = target("scripts planted run", read_and_refuse_scripts_that_run);
    let report = super::run(&target, 0x5c21, 800);
    assert!(!report.failures.is_empty(), "{}", report.describe());
    for failure in &report.failures {
        assert!(
            matches!(&failure.kind, Kind::Panic(words) if words.contains("a changed script ran to its end")),
            "{}",
            report.describe()
        );
        assert!(run(&String::from_utf8_lossy(&failure.input)).1.is_ok());
        if let Some(kept) = &failure.kept {
            let _ = std::fs::remove_file(kept);
        }
    }
}
