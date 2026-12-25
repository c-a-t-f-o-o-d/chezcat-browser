use super::*;

struct NoHost;
impl Host for NoHost {
    fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { Err("No host read".into()) }
    fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { Err("No host write".into()) }
    fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { Err("No host call".into()) }
}

const HELP: &str = "function refused(name,run){try{run()}catch(error){if(error.name!==name)throw 'refused with '+error.name+' '+error.message;return}throw 'not refused: '+run}
    function near(matrix,list,flat){var all=Array.from(matrix.toFloat64Array());if(list.length===6)list=[list[0],list[1],0,0,list[2],list[3],0,0,0,0,1,0,list[4],list[5],0,1];
        if(matrix.is2D!==flat)throw 'is2D '+matrix.is2D+' of '+all;
        all.forEach(function(value,at){if(!(Math.abs(value-list[at])<1e-9)&&!(value!==value&&list[at]!==list[at]))throw 'matrix '+all+' is not '+list})}
    function flat(matrix,a,b,c,d,e,f){near(matrix,[a,b,c,d,e,f],true)}\n";

/// Run a script in a window, which has more functions than the engine alone.
pub(in crate::javascript) fn run_in_window(source: &str) {
    let mut doc = crate::html::parse("<body>");
    doc.scripting_enabled = true;
    let mut forms = crate::forms::Forms::new(&doc);
    let mut page = crate::scripting::Page::for_test();
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
    assert_eq!(page.console_eval(&mut doc, &mut forms, source).errors, 0, "{}", page.report());
}

fn run(source: &str) {
    let mut runtime = Runtime::for_test();
    let end = runtime.execute(&format!("{HELP}{source}\n'done'"), &mut NoHost).unwrap_or_else(|error| panic!("{error}\n{source}"));
    assert_eq!(end.to_text(), "done");
}

#[test]
fn matrices_have_their_interfaces() {
    run("var R=DOMMatrixReadOnly,M=DOMMatrix;
        if(Object.getPrototypeOf(M)!==R||Object.getPrototypeOf(M.prototype)!==R.prototype||Object.getPrototypeOf(R)!==Function.prototype)throw 'ancestry';
        if(M.name!=='DOMMatrix'||R.name!=='DOMMatrixReadOnly'||M.length||R.length||M.fromMatrix===R.fromMatrix||SVGMatrix!==M||WebKitCSSMatrix!==M)throw 'constructors';
        var m=new M,r=new R;if(!(m instanceof R)||r instanceof M||Object.prototype.toString.call(m)!=='[object DOMMatrix]'||Object.prototype.toString.call(r)!=='[object DOMMatrixReadOnly]')throw 'brands';
        ['a','b','c','d','e','f','m11','m12','m13','m14','m21','m22','m23','m24','m31','m32','m33','m34','m41','m42','m43','m44'].forEach(function(name){
            var read=Object.getOwnPropertyDescriptor(R.prototype,name),both=Object.getOwnPropertyDescriptor(M.prototype,name);
            if(read.set||!read.enumerable||!both.set||both.set.name!=='set '+name||read.get.call(m)!==m[name])throw name;
            refused('TypeError',function(){both.set.call(r,1)});refused('TypeError',function(){read.get.call({})});refused('TypeError',function(){read.get.call(new DOMPoint)})});
        ['is2D','isIdentity'].forEach(function(name){if(Object.getOwnPropertyDescriptor(R.prototype,name).set||m[name]!==true)throw name});
        r.a=5;if(r.a!==1||'translateSelf' in r||'setMatrixValue' in r)throw 'read only';
        refused('TypeError',function(){M()});refused('TypeError',function(){M.prototype.translateSelf.call(r)});refused('TypeError',function(){R.prototype.toString.call({})});
        for(var name in {multiplySelf:1,preMultiplySelf:1,translateSelf:1,scaleSelf:1,scale3dSelf:1,rotateSelf:1,rotateFromVectorSelf:1,rotateAxisAngleSelf:1,skewXSelf:1,skewYSelf:1,invertSelf:1})
            if(m[name]()!==m)throw name+' returns another object'");
}

#[test]
fn matrices_are_made_from_numbers_text_and_dictionaries() {
    run("flat(new DOMMatrix,1,0,0,1,0,0);flat(new DOMMatrix(undefined),1,0,0,1,0,0);flat(new DOMMatrix([1,2,3,4,5,6]),1,2,3,4,5,6);
        var deep=[1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],m=new DOMMatrixReadOnly(deep);near(m,deep,false);
        if(m.a!==1||m.b!==2||m.c!==5||m.d!==6||m.e!==13||m.f!==14||m.m13!==3||m.m34!==12||m.m43!==15)throw 'names';
        near(new DOMMatrix([1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1]),[1,0,0,1,0,0],false);
        flat(new DOMMatrix(new Set(['1','2',3,4,5,6])),1,2,3,4,5,6);flat(new DOMMatrix(new Float32Array([1,2,3,4,5,6])),1,2,3,4,5,6);
        [[],[1],[1,2,3,4,5],[1,2,3,4,5,6,7],new Array(17).fill(1)].forEach(function(list){refused('TypeError',function(){new DOMMatrix(list)})});
        refused('TypeError',function(){new DOMMatrix([1,2,3,4,5,1n])});
        var log='',count=0,source={};source[Symbol.iterator]=function(){return {next:function(){log+='n';return {done:count===6,value:{valueOf:function(){log+='v';return ++count}}}}}};
        flat(new DOMMatrix(source),1,2,3,4,5,6);if(log!=='nvnvnvnvnvnvn')throw log;
        flat(new DOMMatrix({toString:function(){return 'scale(2)'}}),2,0,0,2,0,0);refused('SyntaxError',function(){new DOMMatrix(null)});refused('SyntaxError',function(){new DOMMatrix(1)});
        flat(DOMMatrix.fromFloat32Array(new Float32Array([1,2,3,4,5,.5])),1,2,3,4,5,.5);near(DOMMatrixReadOnly.fromFloat64Array(new Float64Array(deep)),deep,false);
        if(!(DOMMatrix.fromFloat32Array(new Float32Array(6)) instanceof DOMMatrix)||DOMMatrixReadOnly.fromFloat32Array(new Float32Array(6)) instanceof DOMMatrix)throw 'maker';
        refused('TypeError',function(){DOMMatrix.fromFloat32Array(new Float64Array(6))});refused('TypeError',function(){DOMMatrix.fromFloat64Array([1,2,3,4,5,6])});
        refused('TypeError',function(){DOMMatrix.fromFloat32Array(new Float32Array(7))});refused('TypeError',function(){DOMMatrix.fromFloat32Array()});
        var part=new Float64Array([9,1,2,3,4,5,6,9]).subarray(1,7);flat(DOMMatrix.fromFloat64Array(part),1,2,3,4,5,6);
        0");
    run_in_window("var gone=new Float32Array(6);structuredClone(gone.buffer,{transfer:[gone.buffer]});var error;try{DOMMatrix.fromFloat32Array(gone)}catch(e){error=e}if(!(error instanceof TypeError))throw 'detached'");
    run("flat(DOMMatrix.fromMatrix(),1,0,0,1,0,0);flat(DOMMatrix.fromMatrix(null),1,0,0,1,0,0);flat(DOMMatrix.fromMatrix({a:2,m22:3,e:4}),2,0,0,3,4,0);
        near(DOMMatrix.fromMatrix({m33:2}),[1,0,0,0,0,1,0,0,0,0,2,0,0,0,0,1],false);near(DOMMatrix.fromMatrix({is2D:false}),[1,0,0,1,0,0],false);
        flat(DOMMatrix.fromMatrix({is2D:true,m13:-0,m44:1,a:NaN,m11:NaN}),NaN,0,0,1,0,0);
        refused('TypeError',function(){DOMMatrix.fromMatrix({a:1,m11:2})});refused('TypeError',function(){DOMMatrix.fromMatrix({f:1,m42:2})});
        refused('TypeError',function(){DOMMatrix.fromMatrix({is2D:true,m43:1})});refused('TypeError',function(){DOMMatrix.fromMatrix({is2D:true,m33:0})});refused('TypeError',function(){DOMMatrix.fromMatrix(1)});
        flat(DOMMatrix.fromMatrix({a:0,m11:-0}),0,0,0,1,0,0);
        var log=[],source=new Proxy({},{get:function(target,name){log.push(name)}});DOMMatrix.fromMatrix(source);
        if(log.join()!=='a,b,c,d,e,f,m11,m12,m21,m22,m41,m42,is2D,m13,m14,m23,m24,m31,m32,m33,m34,m43,m44')throw log.join()");
}

#[test]
fn text_of_transforms_becomes_a_matrix() {
    run("function text(source){return new DOMMatrix(source)}
        flat(text(''),1,0,0,1,0,0);flat(text(' none '),1,0,0,1,0,0);flat(text('matrix(1, 2, 3, 4, 5, 6)'),1,2,3,4,5,6);
        flat(text('translate(10px) scale(2, 3)'),2,0,0,3,10,0);flat(text('scale(2)translate(1in,1pc)'),2,0,0,2,192,32);flat(text('TRANSLATEX(0) translateY(-1e1PX)'),1,0,0,1,0,-10);
        flat(text('rotate(90deg)'),0,1,-1,0,0,0);flat(text('rotate(.25turn)'),0,1,-1,0,0,0);flat(text('rotate(100grad)'),0,1,-1,0,0,0);flat(text('rotate(0)'),1,0,0,1,0,0);
        flat(text('skewX(45deg)'),1,0,1,1,0,0);flat(text('skewY(45deg)'),1,1,0,1,0,0);flat(text('skew(45deg,45deg)'),1,1,1,1,0,0);flat(text('scale(50%)'),.5,0,0,.5,0,0);
        flat(text('translate(calc(1px + 2px * 3), 4px)/* a comment */scaleX(calc(1 + 1))'),2,0,0,1,7,4);flat(text('translate(3px'),1,0,0,1,3,0);
        near(text('translate3d(1px,2px,3px)'),[1,0,0,0,0,1,0,0,0,0,1,0,1,2,3,1],false);near(text('translateZ(0)'),[1,0,0,1,0,0],false);
        near(text('scale3d(2,3,4)'),[2,0,0,0,0,3,0,0,0,0,4,0,0,0,0,1],false);near(text('rotateX(90deg)'),[1,0,0,0,0,0,1,0,0,-1,0,0,0,0,0,1],false);
        near(text('rotateY(90deg)'),[0,0,-1,0,0,1,0,0,1,0,0,0,0,0,0,1],false);near(text('rotateZ(90deg)'),[0,1,-1,0,0,0],false);
        near(text('rotate3d(1,1,1,120deg)'),[0,1,0,0,0,0,1,0,1,0,0,0,0,0,0,1],false);near(text('perspective(200px)'),[1,0,0,0,0,1,0,0,0,0,1,-.005,0,0,0,1],false);
        near(text('matrix3d(1,0,0,0,0,1,0,0,0,0,1,0,5,6,7,1)'),[1,0,0,0,0,1,0,0,0,0,1,0,5,6,7,1],false);
        ['translate(10%)','translate(1em)','translate(5)','rotate(5)','scale(1px)','matrix(1,2)','bogus(1)','translate(1px),scale(2)','none none','scale(2) none','inherit','translate(calc(1px + 1%))',
         'scale(1 2)','perspective(-1px)','translate()','scale(1,)','translate(1vw)','x',' ','rotate(1px)'].forEach(function(source){refused('SyntaxError',function(){new DOMMatrixReadOnly(source)})});
        var m=new DOMMatrix([1,2,3,4,5,6]);refused('SyntaxError',function(){m.setMatrixValue('no')});flat(m,1,2,3,4,5,6);
        if(m.setMatrixValue('translateZ(1px)')!==m||m.is2D||m.m43!==1)throw 'set';flat(m.setMatrixValue('scale(2)'),2,0,0,2,0,0);refused('TypeError',function(){m.setMatrixValue()})");
}

#[test]
fn matrices_change_by_the_rules_of_the_standard() {
    run("var m=new DOMMatrix([1,2,3,4,5,6]);
        flat(m.translate(10,20),1,2,3,4,75,106);flat(m.scale(2),2,4,6,8,5,6);flat(m.scale(2,1),2,4,3,4,5,6);flat(m.scaleNonUniform(1,2),1,2,6,8,5,6);flat(m.scaleNonUniform(3),3,6,3,4,5,6);
        flat(new DOMMatrix().scale(2,2,1,10,10),2,0,0,2,-10,-10);near(new DOMMatrix().scale(1,1,2),[1,0,0,0,0,1,0,0,0,0,2,0,0,0,0,1],false);
        near(new DOMMatrix().scale3d(2,1,2,3),[2,0,0,0,0,2,0,0,0,0,2,0,-1,-2,-3,1],false);
        flat(m.multiply(new DOMMatrix([0,1,-1,0,7,8])),3,4,-1,-2,36,52);flat(m.multiply({e:1}),1,2,3,4,6,8);flat(m.multiply(),1,2,3,4,5,6);
        flat(new DOMMatrix(m).preMultiplySelf({e:1}),1,2,3,4,6,6);flat(m.flipX(),-1,-2,3,4,5,6);flat(m.flipY(),1,2,-3,-4,5,6);flat(m,1,2,3,4,5,6);
        flat(new DOMMatrix().rotate(90),0,1,-1,0,0,0);near(new DOMMatrix().rotate(0,90),[0,0,-1,0,0,1,0,0,1,0,0,0,0,0,0,1],false);near(new DOMMatrix().rotate(90,0),[1,0,0,0,0,0,1,0,0,-1,0,0,0,0,0,1],false);
        flat(new DOMMatrix().rotate(0,0,90),0,1,-1,0,0,0);flat(new DOMMatrix().rotateFromVector(0,5),0,1,-1,0,0,0);flat(new DOMMatrix().rotateFromVector(0,0),1,0,0,1,0,0);
        flat(new DOMMatrix().rotateAxisAngle(0,0,9,90),0,1,-1,0,0,0);flat(new DOMMatrix().rotateAxisAngle(0,0,-1,90),0,-1,1,0,0,0);flat(new DOMMatrix().rotateAxisAngle(0,0,0,90),1,0,0,1,0,0);
        near(new DOMMatrix().rotateAxisAngle(2,2,2,120),[0,1,0,0,0,0,1,0,1,0,0,0,0,0,0,1],false);flat(new DOMMatrix().skewX(45),1,0,1,1,0,0);flat(new DOMMatrix().skewY(45),1,1,0,1,0,0);
        near(new DOMMatrix().translate(0,0,1),[1,0,0,0,0,1,0,0,0,0,1,0,0,0,1,1],false);
        var own=new DOMMatrix;if(own.translateSelf(1,2).scaleSelf(2).rotateSelf(90)!==own)throw 'chain';flat(own,0,2,-2,0,1,2);
        var read=new DOMMatrixReadOnly([1,0,0,1,1,1]);if(!(read.translate(1) instanceof DOMMatrix)||read.e!==1)throw 'result'");
    run("var m=new DOMMatrix([2,0,0,4,6,8]);flat(m.inverse(),.5,0,0,.25,-3,-2);flat(m.multiply(m.inverse()),1,0,0,1,0,0);
        var d=new DOMMatrix('translate3d(1px,2px,3px) rotate3d(1,2,3,40deg) scale3d(2,3,4) perspective(100px)');near(d.multiply(d.inverse()),[1,0,0,1,0,0],false);near(d.inverse().multiply(d),[1,0,0,1,0,0],false);
        var n=NaN,none=[n,n,n,n,n,n,n,n,n,n,n,n,n,n,n,n],zero=new DOMMatrix([1,2,2,4,0,0]);near(zero.inverse(),none,false);flat(zero,1,2,2,4,0,0);near(zero.invertSelf(),none,false);
        near(new DOMMatrix(new Array(16).fill(1)).inverse(),none,false);
        m=new DOMMatrix;m.m13=0;m.m33=1;m.m44=1;m.e=5;if(!m.is2D||m.m41!==5||m.isIdentity)throw 'flat setters';m.m34=-0;if(!m.is2D)throw 'negative zero';m.m33=2;if(m.is2D)throw 'deep setter';m.m33=1;if(m.is2D)throw 'stays deep';
        m.m41='0';if(!m.isIdentity||m.is2D)throw 'identity';var mark={};try{m.a={valueOf:function(){throw mark}}}catch(error){if(error!==mark)throw error}if(m.a!==1)throw 'kept';
        m=new DOMMatrix;m.a={valueOf:function(){m.b=7;return 3}};flat(m,3,7,0,1,0,0);
        m=new DOMMatrix;m.translateSelf({valueOf:function(){m.a=2;return 1}});flat(m,2,0,0,1,2,0)");
}

#[test]
fn matrices_transform_points() {
    run("function is(p,x,y,z,w){if(!(p instanceof DOMPoint)||p.x!==x||p.y!==y||p.z!==z||p.w!==w)throw [p.x,p.y,p.z,p.w]+' is not '+[x,y,z,w]}
        var m=new DOMMatrix([1,2,3,4,5,6]);is(m.transformPoint({x:1,y:1}),9,12,0,1);is(m.transformPoint(),5,6,0,1);is(m.transformPoint({x:1,z:2,w:0}),1,2,2,0);
        var d=new DOMMatrixReadOnly([1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16]);is(d.transformPoint(new DOMPoint(1,2,3,4)),90,100,110,120);
        is(new DOMPoint(1,1).matrixTransform(m),9,12,0,1);is(new DOMPointReadOnly(1,2,3,4).matrixTransform(d),90,100,110,120);is(new DOMPoint(1,2).matrixTransform(),1,2,0,1);
        is(new DOMPoint(1,2).matrixTransform({e:5}),6,2,0,1);refused('TypeError',function(){new DOMPoint().matrixTransform({a:1,m11:2})});
        if(DOMPointReadOnly.prototype.matrixTransform.length||Object.hasOwn(DOMPoint.prototype,'matrixTransform'))throw 'member'");
}

#[test]
fn matrices_become_text_arrays_and_json() {
    run("var m=new DOMMatrix([1,2.5,-3,4,1e21,0]);if(String(m)!=='matrix(1, 2.5, -3, 4, 1e+21, 0)'||''+new DOMMatrix!=='matrix(1, 0, 0, 1, 0, 0)')throw String(m);
        var d=new DOMMatrix('translateZ(3px)');if(d.toString()!=='matrix3d(1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 3, 1)')throw d.toString();
        [NaN,Infinity,-Infinity].forEach(function(value){refused('InvalidStateError',function(){String(new DOMMatrix([value,0,0,1,0,0]))})});
        near(new DOMMatrix(String(m)),[1,2.5,-3,4,1e21,0],true);
        if(JSON.stringify(new DOMMatrix([1,2,3,4,5,6]))!=='{\"a\":1,\"b\":2,\"c\":3,\"d\":4,\"e\":5,\"f\":6,\"m11\":1,\"m12\":2,\"m13\":0,\"m14\":0,\"m21\":3,\"m22\":4,\"m23\":0,\"m24\":0,\"m31\":0,\"m32\":0,\"m33\":1,\"m34\":0,\"m41\":5,\"m42\":6,\"m43\":0,\"m44\":1,\"is2D\":true,\"isIdentity\":false}')
            throw JSON.stringify(new DOMMatrix([1,2,3,4,5,6]));
        var small=new DOMMatrix([.1,0,0,1,0,0]).toFloat32Array();if(!(small instanceof Float32Array)||small.length!==16||small[0]!==Math.fround(.1)||small[15]!==1)throw 'float32';
        var wide=m.toFloat64Array();if(!(wide instanceof Float64Array)||wide.length!==16||wide[1]!==2.5||wide[4]!==-3)throw 'float64';wide[0]=9;if(m.a!==1||m.toFloat64Array()===wide)throw 'a copy'");
}

#[test]
fn copies_keep_the_kind_and_the_elements() {
    run_in_window(&(HELP.to_owned() + "var deep=new DOMMatrix([1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16]),read=new DOMMatrixReadOnly([1,2,3,4,5,NaN]),copy=structuredClone({deep:deep,read:read,again:deep});
        near(copy.deep,[1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],false);flat(copy.read,1,2,3,4,5,NaN);if(copy.deep===deep||copy.again!==copy.deep)throw 'identity';
        if(Object.getPrototypeOf(copy.deep)!==DOMMatrix.prototype||Object.getPrototypeOf(copy.read)!==DOMMatrixReadOnly.prototype)throw 'kind';
        copy.deep.a=99;if(deep.a!==1)throw 'shared';near(structuredClone(DOMMatrix.fromMatrix({is2D:false})),[1,0,0,1,0,0],false)"));
}

#[test]
fn a_stored_matrix_comes_back_in_another_document() {
    let mut source = Runtime::for_capacity_test();
    let Value::Object(root) = source.execute("[new DOMMatrix([1,2,3,4,5,6]),new DOMQuad({x:1},{x:2},{x:3},{x:4})]", &mut NoHost).unwrap() else { panic!("no object") };
    let graph = source.serialize_history_graph(root, source.limits.heap.retained_values, &mut NoHost).unwrap();
    let mut runtime = Runtime::for_capacity_test();
    // The copy also survives a collection before each of its objects.
    super::super::transient_roots::COLLECT_FOR_EVERY_OBJECT.set(true);
    let restored = runtime.history_graph_value(&graph, &mut NoHost);
    super::super::transient_roots::COLLECT_FOR_EVERY_OBJECT.set(false);
    let restored = restored.unwrap();
    runtime.define_global("restored", restored).unwrap();
    runtime.execute("if(!(restored[0] instanceof DOMMatrix)||restored[0].f!==6||!(restored[1] instanceof DOMQuad)||restored[1].p4.x!==4)throw 'restored'", &mut NoHost).unwrap();
}

/// Rectangles and points also give back what they hold.
#[test]
fn dropped_geometry_objects_are_freed() {
    let mut runtime = Runtime::for_test();
    let make = |count: usize| format!("for(var i=0;i<{count};i++){{new DOMMatrix([i,0,0,1,0,0]).translate(1);new DOMPoint(i).matrixTransform();new DOMQuad({{x:i}}).getBounds();new DOMRect(i)}}0;");
    runtime.execute(&format!("var kept=new DOMQuad({{x:7}}),matrix=new DOMMatrix([8,0,0,1,0,0]),rect=new DOMRect(9);{}", make(5)), &mut NoHost).unwrap();
    // Each script leaves its own text, whatever the number of its objects. The
    // first one also leaves the parts of the engine that it starts.
    let left: Vec<_> = [100, 100, 300].into_iter().map(|count| {
        let before = runtime.value_bytes as i64;
        runtime.begin_job();
        runtime.execute(&make(count), &mut NoHost).unwrap();
        runtime.begin_job();
        runtime.collect_in_test().unwrap();
        (runtime.objects.len() - runtime.free_objects.len(), runtime.value_bytes as i64 - before)
    }).collect();
    assert!(left[1] == left[2], "{left:?}");
    // A script can make more of them than fit into the document at once.
    runtime.limits.heap.objects = runtime.objects.len() + 300;
    runtime.begin_job();
    let bytes = runtime.value_bytes as i64;
    runtime.execute(&make(300), &mut NoHost).unwrap();
    runtime.begin_job();
    runtime.collect_in_test().unwrap();
    assert!(runtime.value_bytes as i64 - bytes < left[1].1 + 100, "{} {left:?}", runtime.value_bytes as i64 - bytes);
    runtime.execute("if(kept.p1.x!==7||kept.p2.w!==1||matrix.a!==8||rect.x!==9)throw 'freed'", &mut NoHost).unwrap();
}

/// Every collection between two objects leaves what the call still needs.
#[test]
fn a_collection_at_any_object_loses_nothing() {
    use super::super::transient_roots::COLLECT_FOR_EVERY_OBJECT;
    let mut runtime = Runtime::for_test();
    runtime.execute("var warm=[new DOMMatrix,new DOMQuad,new DOMMatrix().toFloat32Array()];0;", &mut NoHost).unwrap();
    runtime.begin_job();
    COLLECT_FOR_EVERY_OBJECT.set(true);
    let end = runtime.execute("var list={};list[Symbol.iterator]=function(){var n=0;return {next:function(){return {done:n===6,value:{valueOf:function(){return ++n}}}}}};
        var m=new DOMMatrix(list),q=new DOMQuad({x:1},{x:2},{x:3},{x:4}),j=JSON.stringify(q);
        [m.f,q.p4.x,m.multiply(m).a,DOMQuad.fromQuad(q).p2.x,j.length>50,m.toFloat32Array()[13]].join()", &mut NoHost);
    COLLECT_FOR_EVERY_OBJECT.set(false);
    assert_eq!(end.unwrap().to_text(), "6,4,7,2,true,6");
}

#[test]
fn conversions_that_never_end_stop_the_script_and_leave_the_engine_usable() {
    std::thread::Builder::new().stack_size(1024 * 1024).spawn(|| {
        for source in ["var v={valueOf:function(){return DOMMatrix.fromMatrix({a:v}).a}};DOMMatrix.fromMatrix({a:v})", "var g={get a(){return DOMMatrix.fromMatrix(g).a}};DOMMatrix.fromMatrix(g)",
            "var t={toString:function(){return String(new DOMMatrix(t))}};new DOMMatrix(t)", "var l=[1,2,3,4,5,{valueOf:function(){return new DOMMatrix(l).a}}];new DOMMatrix(l)",
            "var i={};i[Symbol.iterator]=function(){new DOMMatrix(i)};new DOMMatrix(i)", "var q={get p1(){return DOMQuad.fromQuad(q).p1}};DOMQuad.fromQuad(q)",
            "var m=new DOMMatrix,s={valueOf:function(){m.translateSelf(s);return 1}};m.translateSelf(s)", "var o={get a(){new DOMPoint().matrixTransform(o)}};new DOMPoint().matrixTransform(o)"] {
            let mut runtime = Runtime::for_test();
            let error = runtime.execute(source, &mut NoHost).unwrap_err();
            assert!(error.contains("call limit"), "{error}\n{source}");
            runtime.begin_job();
            assert_eq!(runtime.execute("new DOMMatrix([3,0,0,1,0,0]).a", &mut NoHost).unwrap().to_number(), 3.);
        }
    }).unwrap().join().unwrap();
}
