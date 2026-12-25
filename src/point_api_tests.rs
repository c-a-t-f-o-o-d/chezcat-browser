use super::*;

struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { Err("No host read".into()) }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { Err("No host write".into()) }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { Err("No host call".into()) }
}

const HELP: &str = "function refused(name,run){try{run()}catch(error){if(error.name!==name)throw 'refused with '+error.name;return}throw 'not refused'}
    function is(point,x,y,z,w){if(!Object.is(point.x,x)||!Object.is(point.y,y)||!Object.is(point.z,z)||!Object.is(point.w,w))
        throw 'point '+[point.x,point.y,point.z,point.w]+' is not '+[x,y,z,w]}\n";

fn run(source: &str) {
    let mut runtime = Runtime::for_test();
    let end = runtime.execute(&format!("{HELP}{source}\n'done'"), &mut NoHost).unwrap_or_else(|error| panic!("{error}\n{source}"));
    assert_eq!(end.to_text(), "done");
}

#[test]
fn points_have_their_interfaces() {
    run("var R=DOMPointReadOnly,P=DOMPoint;
        if(Object.getPrototypeOf(P)!==R||Object.getPrototypeOf(P.prototype)!==R.prototype||Object.getPrototypeOf(R)!==Function.prototype)throw 'ancestry';
        if(P.name!=='DOMPoint'||R.name!=='DOMPointReadOnly'||P.length||R.length||P.fromPoint.length||P.fromPoint===R.fromPoint)throw 'constructors';
        if(SVGPoint!==P||SVGRect!==DOMRect)throw 'aliases';
        var p=new P(1,2,3,4),r=new R(5,6,7,8);is(p,1,2,3,4);is(r,5,6,7,8);is(new P,0,0,0,1);is(new R(undefined,9),0,9,0,1);
        if(!(p instanceof P)||!(p instanceof R)||r instanceof P||String(p)!=='[object DOMPoint]'||String(r)!=='[object DOMPointReadOnly]')throw 'brands';
        ['x','y','z','w'].forEach(function(name){var read=Object.getOwnPropertyDescriptor(R.prototype,name),both=Object.getOwnPropertyDescriptor(P.prototype,name);
            if(read.set||!read.enumerable||!read.configurable||read.get.name!=='get '+name||!both.set||both.set.name!=='set '+name||both.set.length!==1)throw name;
            refused('TypeError',function(){both.get.call(r)});refused('TypeError',function(){both.set.call(r,1)});refused('TypeError',function(){read.get.call({})});
            refused('TypeError',function(){read.get.call(new DOMRect)});if(read.get.call(p)!==p[name])throw 'inherited '+name});
        refused('TypeError',function(){P()});refused('TypeError',function(){P.prototype.x});
        refused('TypeError',function(){Object.getOwnPropertyDescriptor(DOMRectReadOnly.prototype,'x').get.call(p)});
        r.x=1;if(r.x!==5||p.matrixTransform!==R.prototype.matrixTransform)throw 'read only'");
}

#[test]
fn coordinates_are_converted_in_order() {
    run("var log='',value=function(name,result){return {valueOf:function(){log+=name;return result}}};
        is(new DOMPoint(value('x','1.5'),value('y',-0),value('z',NaN),value('w',-Infinity),value('no',1)),1.5,-0,NaN,-Infinity);if(log!=='xyzw')throw log;
        log='';var source={};['x','y','z','w'].forEach(function(name,at){Object.defineProperty(source,name,{get:function(){log+='.'+name;return value(name,at)}})});
        var made=DOMPoint.fromPoint(source);is(made,0,1,2,3);if(log!=='.ww.xx.yy.zz'||!(made instanceof DOMPoint))throw log;
        made=DOMPointReadOnly.fromPoint({y:4});is(made,0,4,0,1);if(made instanceof DOMPoint)throw 'read only';
        is(DOMPoint.fromPoint(),0,0,0,1);is(DOMPoint.fromPoint(null),0,0,0,1);refused('TypeError',function(){DOMPoint.fromPoint(1)});
        var call=DOMPoint.fromPoint;is(call({x:2}),2,0,0,1);
        var p=new DOMPoint(1,2);p.x='7';p.w=undefined;is(p,7,2,0,NaN);var mark={};
        try{p.y={valueOf:function(){throw mark}}}catch(error){if(error!==mark)throw error}is(p,7,2,0,NaN);
        refused('TypeError',function(){p.y=Symbol()});refused('TypeError',function(){p.y=1n});refused('TypeError',function(){new DOMPoint(1n)});
        p.w=1;if(JSON.stringify(p)!=='{\"x\":7,\"y\":2,\"z\":0,\"w\":1}'||Object.keys(p).length)throw JSON.stringify(p)");
}

#[test]
fn conversions_that_never_end_stop_the_script_and_leave_the_engine_usable() {
    std::thread::Builder::new().stack_size(1024 * 1024).spawn(|| {
        for source in ["var v={valueOf:function(){return DOMPoint.fromPoint({x:v}).x}};DOMPoint.fromPoint({x:v})", "var g={get x(){return DOMPoint.fromPoint(g).x}};DOMPoint.fromPoint(g)",
            "var p=new DOMPoint,s={valueOf:function(){p.x=s;return 1}};p.x=s", "var n={valueOf:function(){return new DOMPoint(n).x}};new DOMPoint(n)"] {
            let mut runtime = Runtime::for_test();
            let error = runtime.execute(source, &mut NoHost).unwrap_err();
            assert!(error.contains("call limit"), "{error}");
            runtime.begin_job();
            assert_eq!(runtime.execute("new DOMPoint(3).x", &mut NoHost).unwrap().to_number(), 3.);
        }
    }).unwrap().join().unwrap();
}
