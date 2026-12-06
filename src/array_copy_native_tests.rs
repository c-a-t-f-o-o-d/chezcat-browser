//! Original native array-like copying, authority and recovery witnesses.
use super::*;
struct Native {
    length: Value,
    values: [Value; 3],
    reads: Vec<String>,
    callers: Vec<Option<u32>>,
    allowed: bool,
    deny_after_zero: bool,
    mutate_after_zero: bool,
    fail: Option<&'static str>,
    window_properties: bool,
    compare_calls: usize,
}
impl Default for Native {
    fn default() -> Self {
        Self { length: Value::Number(3.0), values: [Value::String("first".into()),Value::Undefined,Value::StringUnits(vec![0xd800])], reads: Vec::new(), callers: Vec::new(), allowed: true, deny_after_zero: false, mutate_after_zero: false, fail: None, window_properties: false, compare_calls: 0 }
    }
}
impl Host for Native {
    fn owns_property(&self, handle: u32, _: &str) -> bool { handle==1234 && !self.window_properties }
    fn get_with_caller(&mut self, caller: Option<u32>, handle: u32, name: &str) -> Result<Value, String> {
        self.callers.push(caller);self.get(handle,name)
    }
    fn native_access_owner(&self, _: u32) -> Option<u32> { Some(77) }
    fn validate_window_access(&self, _: Option<u32>, owner: u32) -> Result<(), String> {
        assert_eq!(owner,77);
        if self.allowed { Ok(()) } else { Err("Native copy owner access denied".into()) }
    }
    fn get(&mut self, handle: u32, name: &str) -> Result<Value, String> {
        assert_eq!(handle,1234);self.reads.push(name.into());
        if self.fail==Some(name) { return Err("Native copy Get denied".into()); }
        match name {
            "length" => Ok(self.length.clone()),
            "start" | "skip" => Ok(Value::Number(1.0)),
            "0" => {
                if self.deny_after_zero { self.allowed=false; }
                if self.mutate_after_zero { self.values[2]=Value::String("live tail".into());self.length=Value::Number(1.0); }
                Ok(self.values[0].clone())
            }
            "1" => Ok(self.values[1].clone()),
            "2" => Ok(self.values[2].clone()),
            _ => panic!("unexpected native Get: {name}"),
        }
    }
    fn has(&mut self, _: u32, _: &str) -> Result<bool, String> { panic!("copying must use Get, not Has") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("native source must not be written") }
    fn call(&mut self, handle: u32, method: &str, _: &[Value]) -> Result<Value, String> {
        if handle==1234 && method=="observe" {
            assert_eq!(self.reads,["length","0","1","2"]);
            self.compare_calls+=1;self.values=[Value::Undefined,Value::Undefined,Value::Undefined];self.length=Value::Number(0.0);
            return Ok(Value::Undefined);
        }
        if self.window_properties && handle==1234 && method=="revoke" {
            self.allowed=false;return Ok(Value::Undefined);
        }
        panic!("native source must not be called")
    }
}
fn runtime() -> Runtime {
    let mut r=Runtime::for_capacity_test();r.define_global("native",Value::Host(1234)).unwrap();r
}
#[test]
fn array_copy_native_exact_live_get_order_coercion_and_dense_raw_results() {
    for (method,source,expected) in [
        ("reverse","var a=Array.prototype.toReversed.call(native);if(a[0].charCodeAt(0)!==55296||a[1]!==undefined||a[2]!=='first')throw 'reverse values';",vec!["length","2","1","0"]),
        ("with","var a=Array.prototype.with.call(native,{valueOf:function(){return native.start;}},'new');if(a[0]!=='first'||a[1]!=='new'||a[2].charCodeAt(0)!==55296)throw 'with values';",vec!["length","start","0","2"]),
        ("splice","var a=Array.prototype.toSpliced.call(native,{valueOf:function(){return native.start;}},{valueOf:function(){return native.skip;}},'new');if(a[0]!=='first'||a[1]!=='new'||a[2].charCodeAt(0)!==55296)throw 'spliced values';",vec!["length","start","skip","0","2"]),
    ] {
        let mut r=runtime();let mut host=Native::default();
        r.execute("Object.defineProperty(Array.prototype,'0',{configurable:true,set:function(){throw 'prototype setter';}});",&mut host).unwrap();
        r.execute(source,&mut host).unwrap();
        r.execute("delete Array.prototype[0];if(!Array.isArray(a)||a.length!==3||a===native||Object.getPrototypeOf(a)!==Array.prototype)throw 'fresh Array';for(var i=0;i<3;i++){var d=Object.getOwnPropertyDescriptor(a,''+i);if(!d||!d.writable||!d.enumerable||!d.configurable)throw 'dense data';}",&mut host).unwrap();
        assert_eq!(host.reads,expected,"{method}");assert!(r.transient_registration_is_empty());
    }
}
#[test]
fn array_copy_native_captured_length_and_later_live_reads() {
    for source in ["var a=Array.prototype.with.call(native,1,'new');","var a=Array.prototype.toSpliced.call(native,1,1,'new');"] {
        let mut r=runtime();let mut host=Native {mutate_after_zero:true,..Native::default()};
        r.execute(source,&mut host).unwrap();
        r.execute("if(a.length!==3||a[0]!=='first'||a[1]!=='new'||a[2]!=='live tail')throw 'captured/live copy';",&mut host).unwrap();
        assert_eq!(host.reads,["length","0","2"]);assert_eq!(host.length.to_number(),1.0);assert!(r.transient_registration_is_empty());
    }
}
#[test]
fn array_copy_native_owner_denial_initial_and_between_reads_is_not_cached() {
    for source in ["Array.prototype.toSorted.call(native);","Array.prototype.toReversed.call(native);","Array.prototype.with.call(native,1,'new');","Array.prototype.toSpliced.call(native);"] {
        let mut r=runtime();let mut host=Native {allowed:false,..Native::default()};
        let error=r.execute(source,&mut host).unwrap_err();assert!(error.contains("owner access denied"),"{error}");assert!(host.reads.is_empty());assert!(r.transient_registration_is_empty());
        host.allowed=true;r.begin_job();r.execute(source,&mut host).unwrap();assert!(!host.reads.is_empty());assert!(r.transient_registration_is_empty());
    }
    let mut r=runtime();let mut host=Native {deny_after_zero:true,..Native::default()};
    let error=r.execute("Array.prototype.toSpliced.call(native);",&mut host).unwrap_err();
    assert!(error.contains("owner access denied"),"{error}");assert_eq!(host.reads,["length","0"]);assert!(r.transient_registration_is_empty());
    host.allowed=true;host.deny_after_zero=false;host.reads.clear();r.begin_job();r.execute("if(Array.prototype.toSpliced.call(native).length!==3)throw 'recovery';",&mut host).unwrap();assert_eq!(host.reads,["length","0","1","2"]);
}
#[test]
fn array_copy_native_foreign_window_remains_refused_before_get() {
    for source in ["Array.prototype.toSorted.call(native);","Array.prototype.toReversed.call(native);","Array.prototype.with.call(native,0,'new');","Array.prototype.toSpliced.call(native);"] {
        let mut r=runtime();let realm=r.allocate_intrinsic_realm().unwrap();r.window_realms.insert(1234,Some(realm));let mut host=Native::default();
        let error=r.execute(source,&mut host).unwrap_err();assert!(error.contains("foreign Window"),"{error}");assert!(host.reads.is_empty());assert!(r.transient_registration_is_empty());
    }
}
#[test]
fn array_copy_native_capacity_denied_get_fatal_and_fresh_job_recover() {
    for source in ["var a=Array.prototype.toSorted.call(native);","var a=Array.prototype.toReversed.call(native);","var a=Array.prototype.with.call(native,{valueOf:function(){return native.start;}},'new');","var a=Array.prototype.toSpliced.call(native,{valueOf:function(){return native.start;}},1,'new');"] {
        let mut r=runtime();let mut host=Native::default();let cap=r.limits.heap.array_length;r.limits.heap.array_length=2;r.begin_job();
        let error=r.execute(source,&mut host).unwrap_err();assert!(error.contains("Array-like length limit"),"{error}");let expected=if source.contains("toReversed")||source.contains("toSorted"){vec!["length"]}else{vec!["length","start"]};assert_eq!(host.reads,expected);assert!(r.transient_registration_is_empty());
        r.limits.heap.array_length=cap;host.reads.clear();r.begin_job();host.fail=Some("2");
        r.execute("var caught=false,after=false;",&mut host).unwrap();let error=r.execute(&format!("try{{{source}}}catch(e){{caught=true;}}after=true;"),&mut host).unwrap_err();assert!(error.contains("Native copy Get denied"),"{error}");assert!(r.transient_registration_is_empty());
        host.fail=None;r.begin_job();r.execute("if(caught||after)throw 'fatal must not be caught';",&mut host).unwrap();r.execute(source,&mut host).unwrap();r.execute("if(a.length!==3)throw 'fresh job';",&mut host).unwrap();assert!(r.transient_registration_is_empty());
    }
}
#[test]
fn array_copy_native_large_length_empty_splice_and_range_error_without_reads() {
    let mut r=runtime();let mut host=Native {length:Value::Number(f64::INFINITY),..Native::default()};
    r.execute("var a=Array.prototype.toSpliced.call(native,0,Infinity,'only');if(a.length!==1||a[0]!=='only')throw 'small result';var caught;try{Array.prototype.with.call(native,Infinity,'new');}catch(e){caught=e;}if(!(caught instanceof RangeError))throw 'index range';",&mut host).unwrap();assert_eq!(host.reads,["length","length"]);assert!(r.transient_registration_is_empty());
    for source in ["Array.prototype.toSorted.call(native);","Array.prototype.toReversed.call(native);","Array.prototype.with.call(native,0,'new');","Array.prototype.toSpliced.call(native);"] {
        host.reads.clear();host.length=Value::Number(4294967296.0);r.begin_job();
        r.execute(&format!("var caught=undefined;try{{{source}}}catch(e){{caught=e;}}if(!(caught instanceof RangeError))throw 'ArrayCreate maximum';"),&mut host).unwrap();assert_eq!(host.reads,["length"]);assert!(r.transient_registration_is_empty());
    }
}

#[test]
fn array_copy_native_callee_arrays_errors_and_preserved_native_caller() {
    let mut r=runtime();r.bind_browser_global(55).unwrap();let realm=r.allocate_intrinsic_realm().unwrap();let mut host=Native::default();
    for (name,key) in [("ChildReverse","toReversed"),("ChildWith","with"),("ChildSpliced","toSpliced")] {
        let value=r.with_intrinsic_realm(Some(realm),|r|{let a=r.binding_value(r.global_environment,"Array")?;let p=r.read_property(&a,"prototype",&mut host)?;r.read_property(&p,key,&mut host)}).unwrap();r.define_global(name,value).unwrap();
    }
    for name in ["Array","RangeError"] {
        let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();
    }
    r.native_access_caller=None;
    r.execute("for(var method of [ChildReverse,ChildWith,ChildSpliced]){var a=method.call(native,1,'new');if(Object.getPrototypeOf(a)!==ChildArray.prototype||Object.getPrototypeOf([])!==Array.prototype)throw 'callee/caller Array';}",&mut host).unwrap();
    assert!(host.callers.iter().all(|caller|*caller==Some(55)));assert!(!host.callers.is_empty());assert_eq!(r.native_access_caller,None);
    host.callers.clear();r.native_access_caller=Some(Some(999));
    r.execute("ChildSpliced.call(native,0,1,'new');",&mut host).unwrap();assert!(!host.callers.is_empty());assert!(host.callers.iter().all(|caller|*caller==Some(999)));assert_eq!(r.native_access_caller,Some(Some(999)));
    host.callers.clear();r.execute("function copyFromScript(){return ChildSpliced.call(native,0,1,'new');}copyFromScript();",&mut host).unwrap();assert!(!host.callers.is_empty());assert!(host.callers.iter().all(|caller|*caller==Some(55)));assert_eq!(r.native_access_caller,Some(Some(999)));
    host.length=Value::Number(4294967296.0);r.begin_job();
    r.execute("for(var method of [ChildReverse,ChildWith,ChildSpliced]){var caught=undefined;try{method.call(native,0,0);}catch(e){caught=e;}if(!(caught instanceof ChildRangeError)||caught instanceof RangeError)throw 'callee range';}if(Object.getPrototypeOf([])!==Array.prototype)throw 'restore';",&mut host).unwrap();
    assert_eq!(r.active_realm,None);assert_eq!(r.native_access_caller,Some(Some(999)));assert!(r.transient_registration_is_empty());
}

#[test]
fn array_copy_native_window_ordinary_getters_revalidate_after_callback() {
    for (source,first) in [("Array.prototype.toSorted.call(native);","0"),("Array.prototype.toReversed.call(native);","2"),("Array.prototype.with.call(native,2,'new');","0"),("Array.prototype.toSpliced.call(native);","0")] {
        let mut r=runtime();r.define_host_function("revoke",1234,"revoke").unwrap();r.bind_browser_global(1234).unwrap();
        let mut host=Native {window_properties:true,..Native::default()};
        r.execute(&format!("var entered=0,firstReturned=0,later=0;Object.defineProperty(native,'length',{{value:3,configurable:true}});Object.defineProperty(native,'{first}',{{configurable:true,get:function(){{entered++;revoke();firstReturned++;return 'first';}}}});Object.defineProperty(native,'1',{{configurable:true,get:function(){{later++;return 'later';}}}});"),&mut host).unwrap();
        let error=r.execute(source,&mut host).unwrap_err();assert!(error.contains("owner access denied"),"{error}");assert!(host.reads.is_empty());assert!(r.transient_registration_is_empty());
        host.allowed=true;r.begin_job();r.execute("if(entered!==1||firstReturned!==1||later!==0)throw 'denied ordinary getter ran';",&mut host).unwrap();
        r.execute("if(Array.prototype.toSpliced.call(native,0,3,'fresh')[0]!=='fresh')throw 'fresh Window copy';",&mut host).unwrap();assert!(r.transient_registration_is_empty());
    }
}

#[test]
fn array_copy_native_sorted_default_dense_undefined_and_no_species() {
    let mut r=runtime();let mut host=Native::default();
    r.execute("Object.defineProperty(Array.prototype,'0',{configurable:true,set:function(){throw 'prototype setter';}});var a=Array.prototype.toSorted.call(native);delete Array.prototype[0];if(a.length!==3||a[0]!=='first'||a[1].charCodeAt(0)!==55296||a[2]!==undefined)throw 'default UTF16/undefined order';for(var i=0;i<3;i++){var d=Object.getOwnPropertyDescriptor(a,''+i);if(!d||!d.writable||!d.enumerable||!d.configurable)throw 'dense data';}",&mut host).unwrap();
    assert_eq!(host.reads,["length","0","1","2"]);assert_eq!(host.length.to_number(),3.0);assert!(r.transient_registration_is_empty());
}
#[test]
fn array_copy_native_sorted_collects_before_comparing_and_nan_is_stable() {
    for nan in [false,true] {
        let mut r=runtime();r.define_host_function("observe",1234,"observe").unwrap();
        let mut host=Native {values:[Value::String("b".into()),Value::String("a".into()),Value::String("c".into())],..Native::default()};
        let comparator=if nan {"observe();return NaN;"}else{"observe();return a<b?-1:a>b?1:0;"};
        r.execute(&format!("var a=Array.prototype.toSorted.call(native,function(a,b){{{comparator}}});"),&mut host).unwrap();
        let expected=if nan {"b,a,c"}else{"a,b,c"};r.execute(&format!("if(a.join(',')!=='{expected}')throw 'collected stable snapshot';"),&mut host).unwrap();
        assert!(host.compare_calls>0);assert_eq!(host.length.to_number(),0.0);assert!(r.transient_registration_is_empty());
    }
}
#[test]
fn array_copy_native_sorted_callee_realm_and_comparator_validation_before_access() {
    let mut r=runtime();r.bind_browser_global(55).unwrap();let realm=r.allocate_intrinsic_realm().unwrap();let mut host=Native::default();
    let value=r.with_intrinsic_realm(Some(realm),|r|{let a=r.binding_value(r.global_environment,"Array")?;let p=r.read_property(&a,"prototype",&mut host)?;r.read_property(&p,"toSorted",&mut host)}).unwrap();r.define_global("ChildSorted",value).unwrap();
    for name in ["Array","RangeError","TypeError"] {let value=r.with_intrinsic_realm(Some(realm),|r|r.binding_value(r.global_environment,name)).unwrap();r.define_global(&format!("Child{name}"),value).unwrap();}
    r.execute("var comparisons=0,a=ChildSorted.call(native,function(){comparisons++;if(Object.getPrototypeOf([])!==Array.prototype)throw 'caller comparator';return NaN;});if(!comparisons||a.length!==3||Object.getPrototypeOf(a)!==ChildArray.prototype||Object.getPrototypeOf([])!==Array.prototype)throw 'callee/caller Array';",&mut host).unwrap();
    assert!(!host.callers.is_empty());assert!(host.callers.iter().all(|caller|*caller==Some(55)));
    host.reads.clear();host.allowed=false;r.begin_job();
    r.execute("var caught=undefined;try{ChildSorted.call(native,7);}catch(e){caught=e;}if(!(caught instanceof ChildTypeError)||caught instanceof TypeError)throw 'comparator before access';",&mut host).unwrap();assert!(host.reads.is_empty());
    host.allowed=true;host.length=Value::Number(4294967296.0);r.begin_job();
    r.execute("var caught=undefined;try{ChildSorted.call(native);}catch(e){caught=e;}if(!(caught instanceof ChildRangeError)||caught instanceof RangeError)throw 'callee ArrayCreate';",&mut host).unwrap();assert_eq!(host.reads,["length"]);assert_eq!(r.active_realm,None);assert_eq!(r.native_access_caller,None);assert!(r.transient_registration_is_empty());
}

#[test]
fn array_copy_native_sorted_retained_payload_exact_fit_and_short_recovery() {
    for short in [false,true] {
        let mut r=runtime();let mut host=Native {values:[Value::String("z".into()),Value::String("a".repeat(1024)),Value::Undefined],..Native::default()};
        let expected=host.values.iter().map(Value::bytes).sum::<usize>()+3;
        let before=r.value_bytes;let limit=r.limits.heap.retained_values;
        r.limits.heap.retained_values=before+expected-usize::from(short);r.begin_job();
        let result=r.array_to_sorted_nonarray_receiver(Value::Host(1234),&[],&mut host);
        assert_eq!(host.reads,["length","0","1","2"]);assert!(r.transient_registration_is_empty());
        if short {let error=result.unwrap_err();assert!(error.exception.is_none());assert!(error.message.contains("Retained value limit"),"{error:?}");}
        else {let Value::Object(id)=result.unwrap() else {panic!("expected Array")};assert_eq!(r.get_property(id,"0").unwrap().to_text(),"a".repeat(1024));assert_eq!(r.get_property(id,"1").unwrap().to_text(),"z");assert_eq!(r.value_bytes,before+expected);}
        r.limits.heap.retained_values=limit;r.begin_job();host.reads.clear();
        let Value::Object(id)=r.array_to_sorted_nonarray_receiver(Value::Host(1234),&[],&mut host).unwrap() else {panic!("expected recovery Array")};
        assert_eq!(r.get_property(id,"0").unwrap().to_text(),"a".repeat(1024));assert_eq!(host.reads,["length","0","1","2"]);assert!(r.transient_registration_is_empty());
    }
}
