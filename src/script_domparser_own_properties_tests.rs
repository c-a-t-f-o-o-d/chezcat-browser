//! Author state on real parser instances uses the shared ordinary store.
use super::*;
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,s:&str){assert_eq!(p.console_eval(d,f,s).errors,0,"{s}\n{}",p.report());}
fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse("<!doctype html><html><body></body></html>");d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::new();p.set_location(&crate::navigation::address("https://parser-own.test/",&crate::navigation::Location::home()).unwrap());assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);run(&mut d,&mut f,&mut p,"var parser=new DOMParser(),other=new DOMParser(),P=DOMParser.prototype,parse=P.parseFromString;");(d,f,p)}

#[test]
fn native_ordinary_integrity_queries_keep_real_parser_and_implementation_state(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
for(var owner of [parser,other,document.implementation]){
 if(!Object.isExtensible(owner)||Object.isSealed(owner)||Object.isFrozen(owner))throw 'fresh native state';
 Object.defineProperty(owner,'held',{value:7,writable:true,configurable:true});
 Object.seal(owner);if(Object.isExtensible(owner)||!Object.isSealed(owner)||Object.isFrozen(owner))throw 'sealed native data';
 owner.held=8;Object.freeze(owner);if(!Object.isFrozen(owner)||owner.held!==8||Object.getOwnPropertyDescriptor(owner,'held').writable)throw 'frozen native data';
}
if(parse.call(parser,'<title>retained parser</title>','text/html').title!=='retained parser'||document.implementation.createHTMLDocument('retained implementation').title!=='retained implementation')throw 'native methods after integrity';
"#);
}

#[test]
fn domparser_own_properties_shadow_restore_and_independent_native_parsing(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
parser.parseFromString=function(){return 'author';};parser.label='one';other.label='two';
if(parser.parseFromString()!=='author'||!Object.hasOwn(parser,'parseFromString')||other.parseFromString!==parse||other.label!=='two'||parser.label!=='one')throw 'independent state';
var native=parse.call(parser,'<title>native</title><p id="held">body</p>','text/html');
if(native.title!=='native'||native.defaultView!==null||native.body.firstChild.ownerDocument!==native)throw 'native parse owner';
delete parser.parseFromString;if(parser.parseFromString!==parse||Object.hasOwn(parser,'parseFromString')||parser.parseFromString('<title>restored</title>','text/html').title!=='restored')throw 'restored native parse';
for(var fake of [{},Object.create(P),document]){var caught;try{parse.call(fake,'','text/html');}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'genuine parser brand';}
"#);
}

#[test]
fn domparser_own_properties_exact_keys_accessors_and_integrity(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var symbol=Symbol('held'),calls=0,held={value:7};parser['x\ud800']=held;parser['x\ufffd']=2;parser[symbol]=3;
Object.defineProperty(parser,'access',{get:function(){if(this!==parser)throw 'receiver';calls++;return this['x\ud800'];},set:function(v){this['x\ud800']=v;},enumerable:true,configurable:true});
if(Object.keys(parser).join(',')!=='x\ud800,x\ufffd,access'||Object.getOwnPropertyNames(parser).length!==3||Reflect.ownKeys(parser)[3]!==symbol||Object.getOwnPropertyDescriptor(parser,'x\ud800').value!==held||calls)throw 'exact keys and descriptor';
if(parser.access!==held||calls!==1)throw 'getter';parser.access='changed';if(parser['x\ud800']!=='changed'||parser['x\ufffd']!==2)throw 'setter exact units';
Object.freeze(parser);if(!Object.isFrozen(parser)||!Object.isSealed(parser)||Object.isExtensible(parser)||calls!==1)throw 'ordinary integrity without getter';
var caught;try{(function(){'use strict';parser[symbol]=4;})();}catch(e){caught=e;}if(!(caught instanceof TypeError)||parser[symbol]!==3||delete parser['x\ud800'])throw 'frozen slots';
if(parse.call(parser,'<title>frozen</title>','text/html').title!=='frozen'||Object.keys(other).length)throw 'native parse after freeze';
Object.preventExtensions(other);other.newKey=1;if(Object.isExtensible(other)||Object.hasOwn(other,'newKey')||other.parseFromString('<title>other</title>','text/html').title!=='other')throw 'nonextensible parser';
"#);
}

#[test]
fn domparser_own_properties_origin_denial_precedes_author_callbacks_and_recovers(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,calls=0;
Object.defineProperty(parser,'guarded',{get:function(){calls++;return 'owner';},set:function(v){calls++;},enumerable:true,configurable:true});
var read=w.Function('o','return o.guarded;'),write=w.Function('o','o.guarded=1;'),keys=w.Function('o','return Object.keys(o);'),freeze=w.Function('o','return Object.freeze(o);');
if(read(parser)!=='owner'||keys(parser)[0]!=='guarded')throw 'same origin';write(parser);if(calls!==2)throw 'same origin setter';
"#);
 p.set_location(&crate::navigation::address("https://other-parser.test/",&crate::navigation::Location::home()).unwrap());
 for s in ["read(parser);","write(parser);","keys(parser);","freeze(parser);"]{assert_eq!(p.console_eval(&mut d,&mut f,s).errors,1);assert!(p.report().contains("origin"),"{}",p.report());run(&mut d,&mut f,&mut p,"if(calls!==2||!Object.isExtensible(parser)||parse.call(parser,'<title>recovered</title>','text/html').title!=='recovered')throw 'caller recovery';");}
}
