//! Original significant formatting, exact-rounding and refusal witnesses.
use super::*;
struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { panic!("unexpected native read") }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { panic!("unexpected native write") }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { panic!("unexpected native call") }
}
fn succeeds(source:&str) {let mut r=Runtime::for_capacity_test();r.execute(source,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());}
#[test]
fn number_significant_metadata_brand_and_captured_methods() {
    succeeds(r#"
for(var name of ['toExponential','toPrecision']){
 var d=Object.getOwnPropertyDescriptor(Number.prototype,name),f=d.value;
 if(typeof f!=='function'||f.name!==name||f.length!==1||f.prototype!==undefined||!d.writable||d.enumerable||!d.configurable)throw 'descriptor';
 var hits=0,arg={valueOf:function(){hits++;throw 'conversion';}};
 for(var value of [undefined,null,true,'3',{},Object.create(Number.prototype),BigInt('3'),Symbol('x')]){
  var caught=false;try{f.call(value,arg);}catch(e){caught=e instanceof TypeError;}if(!caught||hits)throw 'brand before conversion';
 }
 if(f.call(new Number(1.25),2)!==(name==='toExponential'?'1.25e+0':'1.3'))throw 'boxed slot';
 Number.prototype[name]=17;if(f.call(1.25,2)!==(name==='toExponential'?'1.25e+0':'1.3'))throw 'captured method';Object.defineProperty(Number.prototype,name,d);
}
"#);
}
#[test]
fn number_significant_ties_carry_signed_zero_and_notation_boundaries() {
    succeeds(r#"
for(var c of [[2.5,0,'3e+0'],[-2.5,0,'-3e+0'],[1.25,1,'1.3e+0'],[1.005,2,'1.00e+0'],[9.99,0,'1e+1'],[-0,2,'0.00e+0'],[0.1,20,'1.00000000000000005551e-1']])if(c[0].toExponential(c[1])!==c[2])throw 'exponential exact';
for(var c of [[1.25,2,'1.3'],[-1.25,2,'-1.3'],[9.99,2,'10'],[999,2,'1.0e+3'],[123,5,'123.00'],[0.000001,1,'0.000001'],[0.0000001,1,'1e-7'],[0,4,'0.000'],[-0,4,'0.000'],[0.1,20,'0.10000000000000000555']])if(c[0].toPrecision(c[1])!==c[2])throw 'precision exact';
if((5e-324).toPrecision(3)!=='4.94e-324'||(1.7976931348623157e308).toPrecision(3)!=='1.80e+308')throw 'binary64 exponent extremes';
"#);
}
#[test]
fn number_significant_undefined_shortest_roundtrips_and_all_digit_ranges() {
    succeeds(r#"
for(var x of [0,-0,1,-1,1.25,0.000001,0.0000001,1e20,1e21,5e-324,1.7976931348623157e308,9007199254740991]){
 var s=x.toExponential();if(s.indexOf('e')<0||Number(s)!==x||s!==x.toExponential(undefined))throw 'shortest exponential';
 if(x.toPrecision()!==x.toString()||x.toPrecision(undefined)!==x.toString())throw 'undefined precision';
}
if((1000).toExponential()!=='1e+3'||(0.000001).toExponential()!=='1e-6'||(-0).toExponential()!=='0e+0')throw 'shortest form';
for(var n=0;n<=100;n++){var s=(1.25).toExponential(n),dot=s.indexOf('.'),e=s.indexOf('e');if(n===0?dot!==-1:e-dot-1!==n)throw 'fraction width';}
for(var n=1;n<=100;n++){var s=(1).toPrecision(n);if(s.length!==(n===1?1:n+1))throw 'precision width';}
"#);
}
#[test]
fn number_significant_conversion_abrupt_nonfinite_and_range_order() {
    succeeds(r#"
for(var name of ['toExponential','toPrecision']){
 var f=Number.prototype[name],hits=0,marker={},arg={valueOf:function(){hits++;return 101;}};
 if(f.call(Infinity,arg)!=='Infinity'||hits!==1)throw 'nonfinite bypass range after conversion';
 if(f.call(NaN,-Infinity)!=='NaN')throw 'NaN bypass range';
 arg.valueOf=function(){hits++;throw marker;};var caught;try{f.call(NaN,arg);}catch(e){caught=e;}if(caught!==marker||hits!==2)throw 'nonfinite conversion abrupt';
 for(var invalid of [-1,101,Infinity,-Infinity]){caught=undefined;try{f.call(1,invalid);}catch(e){caught=e;}if(!(caught instanceof RangeError))throw 'finite range';}
 for(var invalid of [Symbol('x'),BigInt('2')]){caught=undefined;try{f.call(NaN,invalid);}catch(e){caught=e;}if(!(caught instanceof TypeError))throw 'numeric conversion';}
 if(f.call(1.25,{valueOf:function(){return {};},toString:function(){return '2.9';}})!==(name==='toExponential'?'1.25e+0':'1.3'))throw 'ordered integer conversion';
}
if((1).toExponential(NaN)!=='1e+0')throw 'NaN integer';var caught=false;try{(1).toPrecision(NaN);}catch(e){caught=e instanceof RangeError;}if(!caught)throw 'precision zero';
"#);
}
#[test]
fn number_significant_actual_intrinsic_realms_and_borrowed_wrappers() {
    let mut r=Runtime::for_capacity_test();let realm=r.allocate_intrinsic_realm().unwrap();
    let values=r.with_intrinsic_realm(Some(realm),|r|Ok((r.binding_value(r.global_environment,"Number")?,r.binding_value(r.global_environment,"TypeError")?,r.binding_value(r.global_environment,"RangeError")?))).unwrap();
    r.define_global("ChildNumber",values.0).unwrap();r.define_global("ChildTypeError",values.1).unwrap();r.define_global("ChildRangeError",values.2).unwrap();
    r.execute(r#"
for(var name of ['toExponential','toPrecision']){
 var f=ChildNumber.prototype[name];if(f.call(new Number(1.25),2)!==(name==='toExponential'?'1.25e+0':'1.3'))throw 'cross realm slot';
 var caught;try{f.call({});}catch(e){caught=e;}if(!(caught instanceof ChildTypeError)||caught instanceof TypeError)throw 'callee brand error realm';
 try{f.call(1,101);}catch(e){caught=e;}if(!(caught instanceof ChildRangeError)||caught instanceof RangeError)throw 'callee range error realm';
}
if((2.5).toExponential(0)!=='3e+0'||Object.getPrototypeOf(new Number(1))!==Number.prototype)throw 'caller restored';
"#,&mut NoHost).unwrap();assert!(r.transient_registration_is_empty());
}
#[test]
fn number_significant_work_output_deadline_refusal_and_fresh_job_recovery() {
    let mut probe=Runtime::for_capacity_test();probe.begin_job();let start=(probe.steps,probe.copy_bytes);
    let expected=probe.number_significant_format(0.1,Some(101),true).unwrap().to_text();let cost=(start.0-probe.steps,start.1-probe.copy_bytes);
    for failure in ["steps","late-steps","copy","late-copy","string","deadline"] {
        let mut r=Runtime::for_capacity_test();r.begin_job();let before=(r.functions.len(),r.objects.len(),r.environments.len(),r.bindings,r.value_bytes);
        match failure {"steps"=>r.steps=0,"late-steps"=>r.steps=cost.0-1,"copy"=>r.copy_bytes=0,"late-copy"=>r.copy_bytes=cost.1-1,"string"=>r.limits.capacity.string_bytes=expected.len()-1,"deadline"=>r.job_deadline=Instant::now()-Duration::from_secs(1),_=>unreachable!()}
        let deadline=r.job_deadline;let e=r.number_significant_format(0.1,Some(101),true).unwrap_err();assert!(e.exception.is_none(),"{failure}");
        assert_eq!((r.functions.len(),r.objects.len(),r.environments.len(),r.bindings,r.value_bytes),before,"{failure}");assert_eq!(r.job_deadline,deadline);assert!(r.transient_registration_is_empty());
        r.begin_job();assert_eq!(r.number_significant_format(2.5,Some(1),true).unwrap().to_text(),"3e+0");
    }
}

// Frozen original expected strings independently computed with Python stdlib
// Decimal.from_float (exact input) and decimal ROUND_HALF_UP, 100 places.
#[test]
fn number_significant_exact_binary64_full_width_coefficients() {
    let mut r=Runtime::for_capacity_test();
    for (bits,expected) in [
        (0x001fffffffffffff, "4.4501477170144022721148195934182639518696390927032912960468522194496444440421538910330590478162701758e-308"),
        (0x3fb999999999999a, "1.0000000000000000555111512312578270211815834045410156250000000000000000000000000000000000000000000000e-1"),
        (0x0000000000000001, "4.9406564584124654417656879286822137236505980261432476442558568250067550727020875186529983636163599238e-324"),
        (0x7fefffffffffffff, "1.7976931348623157081452742373170435679807056752584499659891747680315726078002853876058955863276687817e+308"),
    ] {
        r.begin_job();assert_eq!(r.number_significant_format(f64::from_bits(bits),Some(101),true).unwrap().to_text(),expected);
    }
}
#[test]
fn number_significant_shortest_and_seventeen_digit_native_roundtrips() {
    let mut r=Runtime::for_capacity_test();let mut bits=0x0123456789abcdefu64;
    for _ in 0..128 {
        bits=bits.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let value=f64::from_bits(bits);if !value.is_finite()||value==0.0 {continue;}
        for precision in [None,Some(17)] {
            r.begin_job();let text=r.number_significant_format(value,precision,true).unwrap().to_text();
            assert_eq!(text.parse::<f64>().unwrap().to_bits(),bits,"{text}");
        }
    }
}
#[test]
fn number_significant_fatal_work_refusal_unwinds_real_calls() {
    let mut r=Runtime::for_capacity_test();r.execute("var entered=false,caught=false,after=false;function format(){entered=true;try{(5e-324).toExponential(100);}catch(e){caught=true;}after=true;}",&mut NoHost).unwrap();
    r.begin_job();r.steps=1024;let error=r.execute("format();",&mut NoHost).unwrap_err();
    assert!(error.contains("Execution step limit"),"{error}");assert_eq!((r.eval_depth,r.call_depth,r.evaluation_frames),(0,0,0));assert!(r.transient_registration_is_empty());
    r.begin_job();assert_eq!(r.execute("entered&&!caught&&!after&&(2.5).toExponential(0)==='3e+0';",&mut NoHost).unwrap().to_text(),"true");
}

#[test]
fn number_significant_zero_avoids_subnormal_work_with_small_test_budgets() {
    for value in [0.0,-0.0] {
        for (exponential,expected) in [(true,"0.00e+0"),(false,"0.00")] {
            let mut r=Runtime::for_capacity_test();r.begin_job();r.steps=64;r.copy_bytes=256;
            assert_eq!(r.number_significant_format(value,Some(3),exponential).unwrap().to_text(),expected);
            assert!(r.steps>0);assert!(r.transient_registration_is_empty());
        }
    }
}

#[test]
fn decimal_radix_uses_the_shortest_round_tripping_fraction() {
    succeeds(r#"
for(var pair of [[0.1,'0.1'],[0.1+0.2,'0.30000000000000004'],[5e-324,'5e-324'],
    [0.9999999999999999,'0.9999999999999999'],[1.0000000000000002,'1.0000000000000002']]){
    var text=pair[0].toString(10);
    if(text!==pair[1]||Number(text)!==pair[0])throw text;
}
"#);
}
