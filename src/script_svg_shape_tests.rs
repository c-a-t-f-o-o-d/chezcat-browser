use super::*;
use crate::script_geometry::Geometry;

const HELP: &str = "function $(id){return document.getElementById(id)}
    function refused(name,run){try{run()}catch(error){if(error.name!==name)throw 'refused with '+error.name+' '+error.message;return}throw 'not refused: '+run}
    function near(value,wanted,what){if(typeof value!=='number'||!(Math.abs(value-wanted)<0.01))throw (what||'number')+' '+value+' is not '+wanted}
    function point(p,x,y){if(!(p instanceof DOMPoint))throw 'no point';near(p.x,x,'x');near(p.y,y,'y');if(p.z!==0||p.w!==1)throw 'depth'}
    function box(b,x,y,w,h){if(!(b instanceof DOMRect))throw 'no box';near(b.x,x,'left');near(b.y,y,'top');near(b.width,w,'width');near(b.height,h,'height')}
    function matrix(m,list){if(!(m instanceof DOMMatrix)||!m.is2D)throw 'no matrix '+m;['a','b','c','d','e','f'].forEach(function(name,at){near(m[name],list[at],name)})}
    function make(tag){return document.createElementNS('http://www.w3.org/2000/svg',tag)}";

struct Fixture { doc: Document, forms: Forms, page: Page }

impl Fixture {
    fn new(markup: &str, zoom: f32) -> Self {
        let mut doc = crate::html::parse(&format!("<!DOCTYPE html><title>t</title><body style='margin:0'>{markup}"));
        doc.scripting_enabled = true;
        let forms = Forms::new(&doc);
        let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
        page.set_geometry(Geometry::new(800, 600, zoom, &HashMap::new(), HashMap::new(), &crate::fonts::Book::empty()));
        let mut fixture = Self { doc, forms, page };
        assert_eq!(fixture.page.start(&mut fixture.doc, &mut fixture.forms, &[]).errors, 0);
        fixture.run(HELP);
        fixture
    }
    fn run(&mut self, source: &str) {
        let errors = self.page.console_eval(&mut self.doc, &mut self.forms, source).errors;
        assert_eq!(errors, 0, "{}\n{source}", self.page.report());
    }
}

#[test]
fn drawn_elements_have_their_interfaces() {
    let mut page = Fixture::new("<svg id=svg><g id=g></g><mask id=mask></mask></svg><p id=text>text</p>", 1.);
    page.run("var names={path:'SVGPathElement',rect:'SVGRectElement',circle:'SVGCircleElement',ellipse:'SVGEllipseElement',line:'SVGLineElement',polyline:'SVGPolylineElement',polygon:'SVGPolygonElement'};
        for(var tag in names){var made=make(tag),type=window[names[tag]];
            if(Object.getPrototypeOf(made)!==type.prototype||Object.prototype.toString.call(made)!=='[object '+names[tag]+']'||!(made instanceof SVGGeometryElement)||!(made instanceof SVGGraphicsElement))throw tag;
            if(Object.getPrototypeOf(type)!==SVGGeometryElement)throw 'parent of '+tag;refused('TypeError',function(){new type})}
        if(Object.getPrototypeOf(SVGGeometryElement)!==SVGGraphicsElement||$('g') instanceof SVGGeometryElement||'getTotalLength' in $('g')||'getBBox' in $('mask')||'getBBox' in $('text'))throw 'ancestry'");
    page.run("var G=SVGGraphicsElement.prototype,S=SVGGeometryElement.prototype,R=SVGSVGElement.prototype,all={getBBox:G,getCTM:G,getScreenCTM:G,isPointInFill:S,isPointInStroke:S,getTotalLength:S,getPointAtLength:S,createSVGPoint:R,createSVGMatrix:R,createSVGRect:R};
        for(var name in all){var d=Object.getOwnPropertyDescriptor(all[name],name);if(!d||!d.enumerable||!d.writable||!d.configurable||d.value.name!==name||d.value.length!==(name==='getPointAtLength'?1:0))throw name;
            refused('TypeError',function(){all[name][name].call($('text'),1)});refused('TypeError',function(){all[name][name].call({},1)})}
        refused('TypeError',function(){S.getTotalLength.call($('g'))});refused('TypeError',function(){R.createSVGPoint.call($('g'))});refused('TypeError',function(){G.getBBox.call($('mask'))});
        var svg=$('svg'),p=svg.createSVGPoint(),m=svg.createSVGMatrix(),r=svg.createSVGRect();point(p,0,0);matrix(m,[1,0,0,1,0,0]);box(r,0,0,0,0);
        if(svg.createSVGPoint()===p)throw 'the same point';p.x=3;m.e=4;r.width=5;point(p.matrixTransform(m),7,0)");
}

#[test]
fn boxes_contain_the_chosen_parts() {
    let mut page = Fixture::new("<svg id=svg width=200 height=100 viewBox='0 0 100 50'><g id=g transform='translate(9 9)'><rect id=a x=10 y=5 width=20 height=10 stroke=red stroke-width=4 transform='scale(3)'></rect><circle id=b cx=50 cy=20 r=5></circle></g>
        <clipPath id=c><rect x=12 y=0 width=5 height=100></rect></clipPath><rect id=d x=10 y=5 width=20 height=10 clip-path='url(#c)'></rect><rect id=none width=0 height=5></rect><g id=empty></g></svg>", 1.);
    page.run("box($('a').getBBox(),10,5,20,10);box($('b').getBBox(),45,15,10,10);box($('g').getBBox(),30,15,60,30);
        box($('a').getBBox({stroke:true}),8,3,24,14);box($('a').getBBox({fill:false,stroke:true}),8,3,24,14);box($('a').getBBox({fill:false}),0,0,0,0);box($('a').getBBox(null),10,5,20,10);
        box($('d').getBBox(),10,5,20,10);box($('d').getBBox({clipped:true}),12,5,5,10);box($('empty').getBBox(),0,0,0,0);box(make('rect').getBBox(),0,0,0,0);
        refused('TypeError',function(){$('a').getBBox(1)});var log='';$('a').getBBox(new Proxy({},{get:function(_,name){log+=name+' '}}));if(log!=='clipped fill markers stroke ')throw log;
        var mark={};try{$('a').getBBox({get fill(){throw mark}})}catch(error){if(error!==mark)throw error}
        var first=$('a').getBBox();first.width=99;box($('a').getBBox(),10,5,20,10);
        $('a').setAttribute('width','40');box($('a').getBBox(),10,5,40,10);$('a').remove();box($('g').getBBox(),45,15,10,10)");
}

#[test]
fn matrices_lead_to_the_drawing_and_to_the_window() {
    for zoom in [1., 2.] {
        let mut page = Fixture::new("<div style='height:40px'></div><svg id=svg style='display:block;margin-left:30px;width:200px;height:100px' viewBox='0 0 100 50'>
            <g transform='translate(1 2)'><rect id=a width=10 height=20 transform='scale(3)'></rect></g><svg id=inner x=10 y=10 width=20 height=20 viewBox='0 0 5 5'><rect id=b width=1 height=1></rect></svg></svg>
            <svg style='display:none'><rect id=hidden width=5 height=5></rect></svg>", zoom);
        page.run("matrix($('a').getCTM(),[6,0,0,6,2,4]);matrix($('a').getScreenCTM(),[6,0,0,6,32,44]);matrix($('svg').getScreenCTM(),[2,0,0,2,30,40]);
            matrix($('b').getScreenCTM(),[8,0,0,8,50,60]);if($('hidden').getCTM()!==null||$('hidden').getScreenCTM()!==null||make('rect').getCTM()!==null||make('svg').getScreenCTM()!==null)throw 'not rendered';
            var p=$('svg').createSVGPoint();point(p.matrixTransform($('a').getScreenCTM()),32,44);
            p.x=92;p.y=104;point(p.matrixTransform($('a').getScreenCTM().inverse()),10,10);
            var own=$('a').getCTM();own.e=99;matrix($('a').getCTM(),[6,0,0,6,2,4])");
    }
}

#[test]
fn paths_tell_their_length_and_their_points() {
    let mut page = Fixture::new("<svg id=svg width=200 height=100><path id=a d='M0 0H30V40' fill=none stroke=black stroke-width=2 pathLength=7></path><rect id=r x=10 y=10 width=20 height=10></rect><line id=l x2=3 y2=4></line><circle id=c cx=50 cy=50 r=10></circle><path id=e></path>
        <polygon id=star points='0,0 30,0 30,30 10,30 10,10 20,10 20,40 0,40' fill-rule=evenodd></polygon></svg>", 1.);
    page.run("near($('a').getTotalLength(),70);point($('a').getPointAtLength(40),30,10);point($('a').getPointAtLength(-5),0,0);point($('a').getPointAtLength(1e9),30,40);near($('r').getTotalLength(),60);near($('l').getTotalLength(),5);
        near($('c').getTotalLength(),62.83);point($('l').getPointAtLength('2.5'),1.5,2);
        [NaN,Infinity,undefined].forEach(function(value){refused('TypeError',function(){$('a').getPointAtLength(value)})});refused('TypeError',function(){$('a').getPointAtLength()});
        if($('e').getTotalLength()!==0)throw 'empty';refused('InvalidStateError',function(){$('e').getPointAtLength(0)});
        var made=make('path');made.setAttribute('d','M1 1h10');near(made.getTotalLength(),10);point(made.getPointAtLength(4),5,1);$('a').setAttribute('d','M0 0H5');near($('a').getTotalLength(),5)");
    page.run("function at(x,y){return {x:x,y:y}}var r=$('r'),c=$('c'),l=$('l');
        if(!r.isPointInFill(at(15,15))||!r.isPointInFill(at(10,10))||r.isPointInFill(at(5,15))||r.isPointInFill()||!c.isPointInFill(new DOMPoint(50,45))||c.isPointInFill(at(42,42)))throw 'fill';
        if($('star').isPointInFill(at(15,20))||!$('star').isPointInFill(at(5,20)))throw 'fill rule';
        var a=make('path');a.setAttribute('d','M0 0H30');a.setAttribute('stroke-width','4');if(!a.isPointInStroke(at(15,1.9))||a.isPointInStroke(at(15,2.2))||a.isPointInStroke(at(-1,0)))throw 'stroke';
        [NaN,Infinity,-Infinity].forEach(function(value){if(r.isPointInFill(at(value,15))||r.isPointInStroke(at(15,value)))throw 'not finite'});
        refused('TypeError',function(){r.isPointInFill(1)});var log='';r.isPointInFill({get x(){log+='x';return 15},get y(){log+='y';return {valueOf:function(){log+='Y';return 15}}}});if(log!=='xyY')throw log");
}

/// A conversion can remove the element that is asked about.
#[test]
fn arguments_are_converted_before_the_element_is_measured() {
    let mut page = Fixture::new("<svg id=svg width=200 height=100><rect id=r x=10 y=10 width=20 height=10></rect></svg>", 1.);
    page.run("var r=$('r');box(r.getBBox({get stroke(){r.setAttribute('width','50');return false}}),10,10,50,10);
        point(r.getPointAtLength({valueOf:function(){r.setAttribute('x','0');return 5}}),5,10);
        if(!r.isPointInFill({get x(){r.remove();return 15},y:15}))throw 'outside of the drawing';box(r.getBBox(),0,0,0,0)");
}

#[path = "script_svg_path_data_tests.rs"]
mod path_data;
