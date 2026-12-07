//! Original well-known key identity, descriptor and ordinary-storage witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn clean(r:&Runtime){assert!(r.transient_registration_is_empty());assert_eq!(r.call_depth,0);assert_eq!(r.active_realm,None);}
#[test]
fn well_known_keys_descriptors_descriptions_and_registry_distinction(){
 let mut r=Runtime::for_capacity_test();r.execute(r#"
var names=['asyncIterator','hasInstance','isConcatSpreadable','iterator','match','matchAll','replace','search','species','split','toPrimitive','toStringTag','unscopables'],keys=[];
for(var name of names){var key=Symbol[name],d=Object.getOwnPropertyDescriptor(Symbol,name);if(typeof key!=='symbol'||key.description!=='Symbol.'+name||d.value!==key||d.writable||d.enumerable||d.configurable)throw 'key descriptor';if(keys.includes(key)||Symbol.keyFor(key)!==undefined||Symbol.for('Symbol.'+name)===key||Symbol('Symbol.'+name)===key)throw 'key identity';keys.push(key);}
"#,&mut NoHost).unwrap();clean(&r);
}
#[test]
fn well_known_keys_cross_realm_share_agent_without_new_symbols(){
 let mut r=Runtime::for_capacity_test();let count=r.symbols.len();
 for name in ["ChildSymbol","OtherSymbol"] {
  let realm=r.allocate_intrinsic_realm().unwrap();let ctor=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,"Symbol")).unwrap();r.define_global(name,ctor).unwrap();assert_eq!(r.symbols.len(),count);
 }
 r.execute("for(var name of ['matchAll','replace','search','split'])if(Symbol[name]!==ChildSymbol[name]||Symbol[name]!==OtherSymbol[name])throw 'shared key';",&mut NoHost).unwrap();clean(&r);
}
#[test]
fn well_known_keys_immutable_properties_preserve_cached_values(){
 let mut r=Runtime::for_capacity_test();r.execute(r#"
for(var name of ['matchAll','replace','search','split']){var key=Symbol[name];Symbol[name]=Symbol();if(Symbol[name]!==key||delete Symbol[name])throw 'immutable key';var caught=false;try{(function(){'use strict';Symbol[name]=7;})();}catch(e){caught=e.name==='TypeError';}if(!caught||Symbol[name]!==key)throw 'strict immutable key';if(Reflect.defineProperty(Symbol,name,{value:key})!==true||Reflect.defineProperty(Symbol,name,{value:Symbol()})!==false)throw 'redefinition';}
"#,&mut NoHost).unwrap();clean(&r);
}
#[test]
fn well_known_keys_ordinary_storage_and_weak_key_semantics(){
 let mut r=Runtime::for_capacity_test();r.execute(r#"
var keys=[Symbol.matchAll,Symbol.replace,Symbol.search,Symbol.split],o={},wm=new WeakMap(),ws=new WeakSet();
for(var i=0;i<keys.length;i++){o[keys[i]]=i;wm.set(keys[i],i);ws.add(keys[i]);}
if(Object.keys(o).length!==0||Object.getOwnPropertySymbols(o).length!==4)throw 'symbol storage';
for(var i=0;i<keys.length;i++)if(o[keys[i]]!==i||wm.get(keys[i])!==i||!ws.has(keys[i])||Object.getOwnPropertySymbols(o)[i]!==keys[i])throw 'symbol alias';
var caught=false;try{wm.set(Symbol.for('Symbol.search'),7);}catch(e){caught=e.name==='TypeError';}if(!caught||wm.has(Symbol.for('Symbol.search')))throw 'registered weak key';
"#,&mut NoHost).unwrap();clean(&r);
}
