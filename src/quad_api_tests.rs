use super::*;

struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { Err("No host read".into()) }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { Err("No host write".into()) }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { Err("No host call".into()) }
}

const HELP: &str = "function refused(name,run){try{run()}catch(error){if(error.name!==name)throw 'refused with '+error.name;return}throw 'not refused'}
        function text(q){return [q.p1,q.p2,q.p3,q.p4].map(function(p){return [p.x,p.y,p.z,p.w].join()}).join(' ')}
        function is(q,expected){if(!(q instanceof DOMQuad)||text(q)!==expected)throw text(q)+' is not '+expected}
        function box(q,x,y,width,height){var b=q.getBounds();if(!(b instanceof DOMRect)||!Object.is(b.x,x)||!Object.is(b.y,y)||!Object.is(b.width,width)||!Object.is(b.height,height))throw [b.x,b.y,b.width,b.height].join()}\n";

fn run(source: &str) {
    let mut runtime = Runtime::for_test();
    let end = runtime.execute(&format!("{HELP}{source}\n'done'"), &mut NoHost).unwrap_or_else(|error| panic!("{error}\n{source}"));
    assert_eq!(end.to_text(), "done");
}

#[test]
fn quadrilaterals_are_made_from_points_rectangles_and_quadrilaterals() {
    run("is(new DOMQuad,'0,0,0,1 0,0,0,1 0,0,0,1 0,0,0,1');is(new DOMQuad({x:1,y:2},new DOMPoint(3,4,5,6),undefined,null),'1,2,0,1 3,4,5,6 0,0,0,1 0,0,0,1');
        is(DOMQuad.fromRect({x:1,y:2,width:10,height:-20}),'1,2,0,1 11,2,0,1 11,-18,0,1 1,-18,0,1');is(DOMQuad.fromRect(new DOMRect(1,2,3,4)),'1,2,0,1 4,2,0,1 4,6,0,1 1,6,0,1');is(DOMQuad.fromRect(),'0,0,0,1 0,0,0,1 0,0,0,1 0,0,0,1');
        var q=new DOMQuad({x:1},{x:2},{x:3},{x:4}),copy=DOMQuad.fromQuad(q);is(copy,text(q));if(copy.p1===q.p1)throw 'shared point';
        is(DOMQuad.fromQuad({p3:{y:9}}),'0,0,0,1 0,0,0,1 0,9,0,1 0,0,0,1');is(DOMQuad.fromQuad(),'0,0,0,1 0,0,0,1 0,0,0,1 0,0,0,1');is(DOMQuad.fromQuad(null),text(new DOMQuad));
        refused('TypeError',function(){new DOMQuad(1)});refused('TypeError',function(){DOMQuad.fromQuad(1)});refused('TypeError',function(){DOMQuad.fromRect('x')});refused('TypeError',function(){DOMQuad.fromQuad({p1:1})});
        refused('TypeError',function(){DOMQuad()});
        var log='';function given(name){return new Proxy({},{get:function(_,key){log+=name+key+' '}})}new DOMQuad(given('1'),given('2'));if(log!=='1w 1x 1y 1z 2w 2x 2y 2z ')throw log;
        log='';DOMQuad.fromRect(given(''));if(log!=='height width x y ')throw log");
}

#[test]
fn points_of_a_quadrilateral_stay_the_same_objects() {
    run("var q=new DOMQuad({x:1}),p=q.p1;if(p!==q.p1||!(p instanceof DOMPoint)||q.p1===q.p2)throw 'identity';p.x=5;p.y=-3;box(q,0,-3,5,3);
        q.p1=null;if(q.p1!==p)throw 'read only';
        var P=DOMQuad.prototype;['p1','p2','p3','p4'].forEach(function(name){var d=Object.getOwnPropertyDescriptor(P,name);if(d.set||!d.enumerable||d.get.name!=='get '+name)throw name;refused('TypeError',function(){d.get.call(new DOMMatrix)})});
        if(DOMQuad.length||DOMQuad.fromRect.length||DOMQuad.fromQuad.length||Object.prototype.toString.call(q)!=='[object DOMQuad]')throw 'interface';
        if(JSON.stringify(q)!=='{\"p1\":{\"x\":5,\"y\":-3,\"z\":0,\"w\":1},\"p2\":{\"x\":0,\"y\":0,\"z\":0,\"w\":1},\"p3\":{\"x\":0,\"y\":0,\"z\":0,\"w\":1},\"p4\":{\"x\":0,\"y\":0,\"z\":0,\"w\":1}}'||q.toJSON().p1!==p)throw JSON.stringify(q)");
}

#[test]
fn bounds_and_copies() {
    run("box(new DOMQuad({x:5,y:1},{x:-2,y:8},{x:3,y:3},{x:4,y:-1}),-2,-1,7,9);box(DOMQuad.fromRect({x:1,y:2,width:-10,height:20}),-9,2,10,20);
        box(new DOMQuad({x:NaN,y:1}),NaN,0,NaN,1);box(new DOMQuad({x:Infinity}),0,0,Infinity,0);
        0");
    super::super::matrix_api::tests::run_in_window(&(HELP.to_owned() + "var q=new DOMQuad({x:1},{x:2},{x:3},{x:4}),copy=structuredClone([q,q.p2]);is(copy[0],text(q));if(copy[0]===q||copy[0].p2!==copy[1])throw 'graph';copy[0].p1.x=9;if(q.p1.x!==1)throw 'shared'"));
}
