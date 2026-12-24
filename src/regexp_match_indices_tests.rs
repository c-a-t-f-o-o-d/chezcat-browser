//! Original native match-index positions, aliases, realms and refusal recovery.
use super::*;
struct NoHost;
impl Host for NoHost {
 fn get(&mut self,_:u32,_:&str)->Result<Value,String>{panic!("unexpected native read")}
 fn set(&mut self,_:u32,_:&str,_:Value)->Result<(),String>{panic!("unexpected native write")}
 fn call(&mut self,_:u32,_:&str,_:&[Value])->Result<Value,String>{panic!("unexpected native call")}
}
fn runtime()->Runtime{let mut r=Runtime::for_capacity_test();r.execute("Array;RegExp;",&mut NoHost).unwrap();r.begin_job();r}
fn clean(r:&Runtime){assert!(r.transient_registration_is_empty());assert_eq!(r.call_depth,0);assert_eq!(r.active_realm,None);assert_eq!(r.native_access_caller,None);}
fn counts(r:&Runtime)->(usize,usize,usize,usize){(r.objects.len(),r.properties,r.value_bytes,r.retained_regexp)}
#[test]
fn regexp_match_indices_snapshot_accounts_actual_spare_backing(){
 let mut captures=Vec::with_capacity(11);captures.push(Some((0,1)));
 let mut names=Vec::with_capacity(13);let mut name=String::with_capacity(29);name.push('x');names.push((name,0));
 let expected=std::mem::size_of::<regexp::Match>()+captures.capacity()*std::mem::size_of::<Option<(usize,usize)>>() +names.capacity()*std::mem::size_of::<(String,usize)>()+names[0].0.capacity();
 let found=regexp::Match{captures,named_captures:names,has_indices:true};assert_eq!(found.retained_bytes(),expected);
}
#[test]
fn regexp_match_indices_flags_clones_and_own_metadata(){
 let mut r=runtime();r.execute(r#"
var re=new RegExp('(a)','yusmigd');if(re.flags!=='dgimsuy'||re.hasIndices!==true)throw 'canonical flags';
var clone=new RegExp(re);if(clone.flags!==re.flags||!clone.hasIndices)throw 'clone flags';
clone.compile('a','dv');if(clone.flags!=='dv'||!clone.hasIndices)throw 'compile flags';
var failed=false;try{new RegExp('a','dd')}catch(e){failed=e instanceof SyntaxError}if(!failed)throw 'duplicate d';
var plain=/a/.exec('a');if(Object.prototype.hasOwnProperty.call(plain,'indices'))throw 'plain indices';
var m=/(a)(b)?/d.exec('a');if(!Array.isArray(m.indices)||m.indices.length!==3||m.indices[0].join()!=='0,1'||m.indices[1].join()!=='0,1'||m.indices[2]!==undefined)throw 'indices shape';
if(!Object.prototype.hasOwnProperty.call(m.indices,'2')||Object.keys(m).join()!=='0,1,2,index,input,groups,indices'||Object.keys(m.indices).join()!=='0,1,2,groups')throw 'own shape';
for(var key of ['indices']){var desc=Object.getOwnPropertyDescriptor(m,key);if(!desc.writable||!desc.enumerable||!desc.configurable)throw 'result attributes'}
var desc=Object.getOwnPropertyDescriptor(m.indices,'groups');if(!desc.writable||!desc.enumerable||!desc.configurable||desc.value!==undefined)throw 'groups attributes';
var desc=Object.getOwnPropertyDescriptor(m.indices[0],'0');if(!desc.writable||!desc.enumerable||!desc.configurable)throw 'pair attributes';
Object.defineProperty(re,'hasIndices',{get:function(){throw 'author getter'}});re.lastIndex=0;if(re.exec('a').indices[0][1]!==1)throw 'internal flag';
"#,&mut NoHost).unwrap();clean(&r);
}
#[test]
fn regexp_match_indices_exact_utf16_sticky_empty_and_lookbehind(){
 let mut r=runtime();r.execute(r#"
var input='x😀\ud800a',re=/(😀)(\ud800)(a)?/dg,m=re.exec(input);
if(m.index!==1||m.indices[0].join()!=='1,5'||m.indices[1].join()!=='1,3'||m.indices[2].join()!=='3,4'||m.indices[3].join()!=='4,5'||re.lastIndex!==5)throw 'raw positions';
re=/./dug;m=re.exec('😀a');if(m.indices[0].join()!=='0,2'||re.lastIndex!==2)throw 'unicode first';m=re.exec('😀a');if(m.indices[0].join()!=='2,3')throw 'unicode second';
re=/(a)?/dy;re.lastIndex=1;m=re.exec('ba');if(m.indices[0].join()!=='1,2'||m.indices[1].join()!=='1,2')throw 'sticky';
re=/(?:)/dg;re.lastIndex=1;m=re.exec('ab');if(m.indices[0].join()!=='1,1'||re.lastIndex!==1)throw 'empty';
m=/(?<=(?<behind>a))(?<now>b)/d.exec('ab');if(m.indices[0].join()!=='1,2'||m.indices.groups.behind.join()!=='0,1'||m.indices.groups.now.join()!=='1,2')throw 'lookbehind';
"#,&mut NoHost).unwrap();clean(&r);
}
#[test]
fn regexp_match_indices_named_alias_identity_equal_ranges_and_alternatives(){
 let mut r=runtime();r.execute(r#"
var m=/(?<outer>(?<inner>a))/d.exec('a'),i=m.indices;
if(i[0]===i[1]||i[1]===i[2]||i[0]===i[2]||i.groups.outer!==i[1]||i.groups.inner!==i[2])throw 'equal-range identity';
i[1][0]=99;if(i.groups.outer[0]!==99||i[0][0]!==0||i[2][0]!==0||m.groups.outer!=='a')throw 'pair alias';
if(Object.getPrototypeOf(i.groups)!==null||Object.keys(i.groups).join()!=='outer,inner')throw 'named dictionary';
for(var text of ['a','b']){m=/(?<x>a)|(?<x>b)/d.exec(text);var n=text==='a'?1:2;if(m.indices.groups.x!==m.indices[n]||m.indices[3-n]!==undefined||m.groups.x!==text)throw 'alternative alias'}
m=/(?<x>a)?(?<other>b)?/d.exec('');if(m.indices.groups.x!==undefined||m.indices.groups.other!==undefined||!Object.prototype.hasOwnProperty.call(m.indices.groups,'x'))throw 'unmatched names';
m=/(?<__proto__>a)/d.exec('a');if(Object.getPrototypeOf(m.indices.groups)!==null||m.indices.groups.__proto__!==m.indices[1])throw 'prototype name';
"#,&mut NoHost).unwrap();clean(&r);
}
#[test]
fn regexp_match_indices_string_consumers_keep_capture_meanings(){
 let mut r=runtime();r.execute(r#"
var m='ba'.match(/(?<x>a)/d);if(m.indices.groups.x!==m.indices[1]||m.indices[1].join()!=='1,2')throw 'nonglobal match';
m='aa'.match(/a/dg);if(m.join()!=='a,a'||Object.prototype.hasOwnProperty.call(m,'indices'))throw 'global string result';
if('ab'.replace(/(?<x>a)/d,'<$<x>>')!=='<a>b')throw 'replacement named value';
if('a,b'.split(/(?<comma>,)/d).join('|')!=='a|,|b')throw 'split named value';
var seen=false;'ab'.replace(/(?<x>a)/d,function(full,x,pos,input,groups){seen=full==='a'&&x==='a'&&pos===0&&input==='ab'&&groups.x==='a';return x});if(!seen)throw 'replacement callback';
"#,&mut NoHost).unwrap();clean(&r);
}
#[test]
fn regexp_match_indices_actual_native_exec_realm_for_all_arrays(){
 let mut r=runtime();let realm=r.allocate_intrinsic_realm().unwrap();for name in ["RegExp","Array"]{let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();}
 r.execute("var re=new ChildRegExp('(a)','d'),m=re.exec('a');if(Object.getPrototypeOf(m)!==ChildArray.prototype||Object.getPrototypeOf(m.indices)!==ChildArray.prototype||Object.getPrototypeOf(m.indices[1])!==ChildArray.prototype)throw 'child index realm';m=RegExp.prototype.exec.call(re,'a');if(Object.getPrototypeOf(m)!==Array.prototype||Object.getPrototypeOf(m.indices)!==Array.prototype||Object.getPrototypeOf(m.indices[1])!==Array.prototype)throw 'borrowed index realm';",&mut NoHost).unwrap();clean(&r);
}
#[test]
fn regexp_match_indices_late_refusal_rolls_back_and_recovers(){
 for stage in ["indices","pair","dictionary","outerStore"]{
 let mut r=runtime();let Value::Object(id)=r.execute("var re=/(?<x>a)/dg;re;",&mut NoHost).unwrap()else{panic!("regexp")};r.begin_job();let limits=r.limits;r.fill_object_slots(100);let baseline=counts(&r);
 match stage{"indices"=>r.limits.heap.objects=r.objects.len()+2,"pair"=>r.limits.heap.objects=r.objects.len()+3,"dictionary"=>r.limits.heap.objects=r.objects.len()+5,_=>r.limits.heap.properties=r.properties+14}
 for _ in 0..16{r.begin_job();r.set_property(id,"lastIndex".into(),Value::Number(0.0)).unwrap();let copies=r.copy_bytes;let error=r.hold_new_objects(|r|r.regexp_method(id,"exec",&[Value::String("a".into())],&mut NoHost)).unwrap_err();assert!(error.exception.is_none()&&error.message.contains(if stage=="outerStore"{"Object property limit reached"}else{"Object identity limit"}),"{stage}: {}",error.message);assert_eq!(counts(&r),baseline,"{stage}");assert!(r.copy_bytes<copies);assert!(matches!(r.get_property(id,"lastIndex").unwrap(),Value::Number(n) if n==1.0));clean(&r);}
 r.limits=limits;r.begin_job();r.execute("re.lastIndex=0;var m=re.exec('a');if(m.indices.groups.x!==m.indices[1]||m.indices[1].join()!=='0,1'||re.lastIndex!==1)throw 'indices refusal recovery';",&mut NoHost).unwrap();clean(&r);
 }
}
#[test]
fn regexp_match_indices_last_index_conversion_uses_matched_flag_snapshot(){
 let mut r=runtime();r.execute(r#"
var re=/a/g;re.lastIndex={valueOf:function(){re.compile('a','dg');return 0}};var m=re.exec('a');if(!m.indices||m.indices[0].join()!=='0,1')throw 'enable indices';
re.lastIndex={valueOf:function(){re.compile('a','g');return 0}};m=re.exec('a');if(Object.prototype.hasOwnProperty.call(m,'indices'))throw 'disable indices';
"#,&mut NoHost).unwrap();clean(&r);
}
#[test]
fn regexp_match_indices_native_test_needs_no_result_objects(){
 let mut r=runtime();r.execute("var re=/(?<x>a)/dg,test=RegExp.prototype.test;test.call(re,'a');",&mut NoHost).unwrap();let test=r.binding_value(r.global_environment,"test").unwrap();let re=r.binding_value(r.global_environment,"re").unwrap();let Value::Object(id)=re else{panic!("regexp")};r.begin_job();let baseline=counts(&r);let limit=r.limits.heap.objects;r.limits.heap.objects=r.objects.len();
 for _ in 0..16{r.begin_job();r.set_property(id,"lastIndex".into(),Value::Number(0.0)).unwrap();assert!(matches!(r.call_value(test.clone(),&[Value::String("a".into())],re.clone(),&mut NoHost).unwrap(),Value::Bool(true)));assert_eq!(counts(&r),baseline);assert!(matches!(r.get_property(id,"lastIndex").unwrap(),Value::Number(n) if n==1.0));clean(&r);}
 r.limits.heap.objects=limit;r.begin_job();r.execute("re.lastIndex=0;var m=re.exec('a');if(m.indices.groups.x!==m.indices[1])throw 'test recovery';",&mut NoHost).unwrap();clean(&r);
}
