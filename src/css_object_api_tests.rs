//! The CSS object as a namespace, escape(), and what supports() asks for.
use super::*;

#[derive(Default)]
struct Asked(Vec<(String, Option<String>)>);

impl Host for Asked {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { Err("No host read".into()) }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { Err("No host write".into()) }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { Err("No host call".into()) }
    fn css_supports(&mut self, text: &str, value: Option<&str>) -> Result<bool, String> {
        self.0.push((text.into(), value.map(str::to_owned)));
        Ok(value.is_some())
    }
}

const HELP: &str = r#"
function is(a,b,what){if(a!==b)throw what+': '+String(a)+' instead of '+String(b);}
function thrown(f){try{f();}catch(e){return e.name||e;}return 'nothing';}
"#;

fn run(source: &str) -> Asked {
    let (mut runtime, mut host) = (Runtime::for_test(), Asked::default());
    runtime.execute(&format!("{HELP}{source}"), &mut host).unwrap_or_else(|error| panic!("{error}"));
    host
}

#[test]
fn the_css_object_is_a_namespace_with_two_functions() {
    run(r#"
is(typeof CSS,'object','kind');is(Object.prototype.toString.call(CSS),'[object CSS]','name');
is(Object.getPrototypeOf(CSS),Object.prototype,'prototype');is(thrown(function(){new CSS();}),'TypeError','not a constructor');is(thrown(function(){CSS();}),'TypeError','not a function');
is(Object.keys(CSS).join(),'escape,supports','members');
['escape','supports'].forEach(function(name){var d=Object.getOwnPropertyDescriptor(CSS,name);is([d.writable,d.enumerable,d.configurable,d.value.name,d.value.length].join(),'true,true,true,'+name+',1',name);
is(thrown(function(){new CSS[name]('a');}),'TypeError',name+' makes nothing');is(thrown(function(){CSS[name]();}),'TypeError',name+' without an argument');});
var tag=Object.getOwnPropertyDescriptor(CSS,Symbol.toStringTag);is([tag.value,tag.writable,tag.enumerable,tag.configurable].join(),'CSS,false,false,true','tag');
var escape=CSS.escape;is(escape('1'),'\\31 ','no receiver');CSS.escape=1;is(CSS.escape,1,'a page can replace it');CSS=2;is(CSS,2,'also the object');
"#);
}

#[test]
fn escape_writes_an_identifier() {
    run(r#"
[['','' ],['abc','abc'],['a_B-9','a_B-9'],['\0','\ufffd'],['a\0b','a\ufffdb'],['\ufffd','\ufffd'],
 ['0a','\\30 a'],['9','\\39 '],['a0b','a0b'],['-0a','-\\30 a'],['-9','-\\39 '],['--0a','--0a'],['a-0','a-0'],['-','\\-'],['-a','-a'],['--','--'],
 ['\x01\x02\x1e\x1f','\\1 \\2 \\1e \\1f '],['a\tb\n','a\\9 b\\a '],['\x7f','\\7f '],
 ['a b','a\\ b'],['.#:[]','\\.\\#\\:\\[\\]'],['"\'\\','\\"\\\'\\\\'],['a/b|c','a\\/b\\|c'],['1/2','\\31 \\/2'],
 ['\u00e4\u4e2d','\u00e4\u4e2d'],['\ud83d\ude3a','\ud83d\ude3a']].forEach(function(pair){is(CSS.escape(pair[0]),pair[1],JSON.stringify(pair[0]));});
// A sign that no name can have, and half of a character.
is(CSS.escape('\u00d7'),'\\\u00d7','a multiplication sign');is(CSS.escape('a\ud83d'),'a\ufffd','half of a character');
"#);
}

#[test]
fn arguments_become_text_in_order_and_choose_the_kind_of_question() {
    let asked = run(r#"
var log=[];function told(name,text){return {toString:function(){log.push(name);return text;}};}
is(CSS.escape(told('ident','7')),'\\37 ','an object');is(CSS.escape(null),'null','null');is(CSS.escape(undefined),'undefined','undefined');is(CSS.escape(1.5),'\\31 \\.5','a number');
is(CSS.supports(told('property','color'),told('value','red')),true,'two');is(log.join(),'ident,property,value','order');
is(CSS.supports('(color: red)'),false,'one');is(CSS.supports('color',undefined),true,'an undefined value is one');is(CSS.supports('color','red','more'),true,'a third is left out');
is(thrown(function(){CSS.escape(Symbol());}),'TypeError','a symbol');is(thrown(function(){CSS.supports('color',Symbol());}),'TypeError','a symbol as value');
is(thrown(function(){CSS.supports({toString:function(){throw 'own';}},'red');}),'own','an exception of the page');
"#);
    let asked: Vec<_> = asked.0.iter().map(|(text, value)| (text.as_str(), value.as_deref())).collect();
    assert_eq!(asked, [("color", Some("red")), ("(color: red)", None), ("color", Some("undefined")), ("color", Some("red"))]);
}
