//! The font has 1000 units per em. V advances 680, A 680 and a space 300,
//! A followed by V kerns by -80, ascent is 900 and descent is 200.
use super::*;
use crate::script_geometry::Geometry;

const HELP: &str = "function $(id){return document.getElementById(id)}
    function refused(name,run){try{run()}catch(error){if(error.name!==name||name==='IndexSizeError'&&error.code!==1)throw 'refused with '+error.name+' '+error.message;return}throw 'not refused: '+name}
    function near(value,wanted,what){if(typeof value!=='number'||!(Math.abs(value-wanted)<0.01))throw (what||'number')+' '+value+' is not '+wanted}
    function point(p,x,y){if(!(p instanceof DOMPoint))throw 'no point';near(p.x,x,'x');near(p.y,y,'y');if(p.z!==0||p.w!==1)throw 'depth'}
    function box(b,x,y,w,h){if(!(b instanceof DOMRect))throw 'no box';near(b.x,x,'left');near(b.y,y,'top');near(b.width,w,'width');near(b.height,h,'height')}
    function make(tag){return document.createElementNS('http://www.w3.org/2000/svg',tag)}";

struct Fixture { doc: Document, forms: Forms, page: Page }

impl Fixture {
    fn new(markup: &str, zoom: f32) -> Self {
        let mut doc = crate::html::parse(markup);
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
        let errors = crate::image::with_text_font(crate::image::TEXT_LETTERS, || self.page.console_eval(&mut self.doc, &mut self.forms, source).errors);
        assert_eq!(errors, 0, "{}\n{source}", self.page.report());
    }
}

/// A page with one drawing whose text has a size of 100 units.
fn drawing(body: &str) -> Fixture { Fixture::new(&format!("<!DOCTYPE html><title>t</title><svg id=svg width=400 height=200 font-size=100>{body}</svg><p id=text>text</p>"), 1.) }

#[test]
fn text_elements_have_their_interfaces() {
    drawing("<text id=t>V<tspan id=s>V</tspan></text><rect id=r />").run("var names={text:'SVGTextElement',tspan:'SVGTSpanElement',textPath:'SVGTextPathElement'};
        for(var tag in names){var made=make(tag),type=window[names[tag]];
            if(Object.getPrototypeOf(made)!==type.prototype||Object.prototype.toString.call(made)!=='[object '+names[tag]+']'||!(made instanceof SVGTextContentElement)||!(made instanceof SVGGraphicsElement))throw tag;
            if(made instanceof SVGTextPositioningElement!==(tag!=='textPath'))throw 'positioning '+tag;refused('TypeError',function(){new type})}
        var P=SVGTextContentElement.prototype,lengths={getNumberOfChars:0,getComputedTextLength:0,getSubStringLength:2,getStartPositionOfChar:1,getEndPositionOfChar:1,
            getExtentOfChar:1,getRotationOfChar:1,getCharNumAtPosition:0};
        for(var name in lengths){if(P[name].length!==lengths[name]||P[name].name!==name||!(name in $('t'))||name in $('r'))throw name;
            refused('TypeError',function(){P[name].call($('r'),0,0)});refused('TypeError',function(){P[name].call($('text'),0,0)})}
        if('selectSubString' in P||'textLength' in P)throw 'members without a function'");
}

#[test]
fn lengths_are_the_advances_of_the_painter() {
    drawing("<text id=t x=10 y=100>AV <tspan id=s dx=20 letter-spacing=5>VV</tspan></text><text id=w word-spacing=7>  V  V  </text><text id=e></text>
        <text id=l textLength=500>VV</text><text id=g textLength=500 lengthAdjust=spacingAndGlyphs>VV</text>").run("var t=$('t'),s=$('s');
        if(t.getNumberOfChars()!==5||s.getNumberOfChars()!==2||$('w').getNumberOfChars()!==3||$('e').getNumberOfChars()!==0)throw 'characters '+$('w').getNumberOfChars();
        near(t.getComputedTextLength(),68-8+68+30+146);near(s.getComputedTextLength(),146);near($('w').getComputedTextLength(),173);near($('e').getComputedTextLength(),0);
        near($('l').getComputedTextLength(),136);near($('g').getComputedTextLength(),136);
        near(t.getSubStringLength(0,1),60);near(t.getSubStringLength(1,2),98);near(t.getSubStringLength(3,99),146);near(t.getSubStringLength(2,0),0);
        near(t.getSubStringLength(3,-1),146);near(t.getSubStringLength('1',{valueOf:function(){return 1.9}}),68);
        refused('IndexSizeError',function(){t.getSubStringLength(5,1)});refused('IndexSizeError',function(){t.getSubStringLength(-1,1)});refused('IndexSizeError',function(){$('e').getSubStringLength(0,0)});
        refused('TypeError',function(){t.getSubStringLength(1)});refused('TypeError',function(){t.getSubStringLength(Symbol(),1)});refused('TypeError',function(){t.getSubStringLength(0,1n)});
        near(t.getSubStringLength(4294967296,1),60);near(t.getSubStringLength(NaN,1),60)");
}

#[test]
fn positions_follow_the_layout() {
    drawing("<text id=t x=10 y=100>AV<tspan id=s x=200 dy=20 rotate=90>V</tspan></text><text id=m x=200 y=50 text-anchor=middle>VV</text>
        <text id=b x=0 y=100>V<tspan baseline-shift=10>V</tspan></text><text id=c x=0 y=100 dominant-baseline=hanging>V</text>
        <text id=g x=0 y=100 textLength=272 lengthAdjust=spacingAndGlyphs>VV</text>").run("var t=$('t');
        point(t.getStartPositionOfChar(0),10,100);point(t.getEndPositionOfChar(0),70,100);point(t.getStartPositionOfChar(1),70,100);point(t.getEndPositionOfChar(1),138,100);
        box(t.getExtentOfChar(1),70,10,68,110);near(t.getRotationOfChar(1),0);
        point(t.getStartPositionOfChar(2),200,120);point(t.getEndPositionOfChar(2),200,188);near(t.getRotationOfChar(2),90);box(t.getExtentOfChar(2),180,120,110,68);
        point($('s').getStartPositionOfChar(0),200,120);refused('IndexSizeError',function(){$('s').getStartPositionOfChar(1)});
        ['getStartPositionOfChar','getEndPositionOfChar','getExtentOfChar','getRotationOfChar'].forEach(function(name){
            refused('IndexSizeError',function(){t[name](3)});refused('TypeError',function(){t[name]()})});
        point($('m').getStartPositionOfChar(0),132,50);point($('m').getEndPositionOfChar(1),268,50);
        point($('b').getStartPositionOfChar(1),68,90);box($('b').getExtentOfChar(1),68,0,68,110);
        point($('c').getStartPositionOfChar(0),0,100);box($('c').getExtentOfChar(0),0,82,68,110);
        point($('g').getEndPositionOfChar(0),136,100);point($('g').getStartPositionOfChar(1),136,100);near($('g').getSubStringLength(0,1),68)");
}

#[test]
fn a_point_finds_its_character() {
    drawing("<text id=t x=10 y=100>AV<tspan id=s x=200 dy=20 rotate=90>V</tspan></text>").run("var t=$('t'),s=$('s');
        function at(x,y){return t.getCharNumAtPosition({x:x,y:y})}
        if(at(30,100)!==0||at(100,20)!==1||at(100,5)!==-1||at(100,125)!==-1||at(9,100)!==-1||at(280,130)!==2||at(175,130)!==-1)throw 'cells';
        if(s.getCharNumAtPosition(new DOMPoint(280,130))!==0||s.getCharNumAtPosition({x:30,y:100})!==-1)throw 'inside';
        if(t.getCharNumAtPosition()!==-1||t.getCharNumAtPosition(null)!==-1)throw 'origin';t.setAttribute('x',-20);if(t.getCharNumAtPosition()!==-1)throw 'above';
        t.setAttribute('y',50);if(t.getCharNumAtPosition()!==0)throw 'moved';
        refused('TypeError',function(){t.getCharNumAtPosition(1)});refused('TypeError',function(){t.getCharNumAtPosition({x:1n})});if(at(NaN,0)!==-1)throw 'no number'");
}

#[test]
fn marks_pairs_and_directions_are_one_character_each() {
    drawing("<text id=m x=50 y=100>\u{5d0}\u{5b8}\u{5d0}\u{5b8}</text><text id=p x=0 y=100>V\u{1f600}V</text><text id=i x=0 y=100>V\u{200b}V</text>
        <text id=j x=50 y=100>\u{644}\u{627}V</text><text id=v x=200 y=10 writing-mode=vertical-rl>\u{4e2d}V</text>").run("var m=$('m'),p=$('p');
        if(m.getNumberOfChars()!==4||p.getNumberOfChars()!==4||$('i').getNumberOfChars()!==3)throw 'units';
        near(m.getComputedTextLength(),136);near(m.getSubStringLength(1,1),0);near(m.getSubStringLength(0,2),68);
        point(m.getStartPositionOfChar(0),186,100);point(m.getEndPositionOfChar(0),118,100);point(m.getStartPositionOfChar(1),186,100);point(m.getEndPositionOfChar(3),50,100);
        box(m.getExtentOfChar(1),118,10,68,110);if(m.getCharNumAtPosition({x:60,y:100})!==2)throw 'first of its letter';
        point(p.getStartPositionOfChar(1),68,100);point(p.getStartPositionOfChar(2),68,100);near(p.getSubStringLength(2,1),0);
        point($('i').getStartPositionOfChar(1),68,100);point($('i').getEndPositionOfChar(1),136,100);near($('i').getSubStringLength(1,1),0);
        point($('j').getEndPositionOfChar(0),50,100);point($('j').getEndPositionOfChar(1),50,100);near($('j').getSubStringLength(1,1),0);near($('j').getComputedTextLength(),136);
        near($('v').getRotationOfChar(0),90);point($('v').getStartPositionOfChar(0),200,10);point($('v').getEndPositionOfChar(0),200,110);point($('v').getEndPositionOfChar(1),200,178)");
}

#[test]
fn text_on_a_path_reports_the_turned_characters() {
    drawing("<path id=down d='M200 20V180'/><path id=short d='M100 60H190'/><text font-size=50><textPath id=t href=#down startOffset=20>VV</textPath></text>
        <text font-size=50 id=o><textPath href=#short>VVVV</textPath></text><text font-size=50 id=n><textPath href=#none>V</textPath></text>").run("var t=$('t'),o=$('o');
        point(t.getStartPositionOfChar(0),200,40);point(t.getEndPositionOfChar(1),200,108);near(t.getRotationOfChar(1),90);
        if(o.getNumberOfChars()!==4)throw 'all count';near(o.getComputedTextLength(),136);point(o.getEndPositionOfChar(1),168,60);
        point(o.getEndPositionOfChar(3),202,60);if($('n').getNumberOfChars()!==0)throw 'no path'");
}

#[test]
fn text_that_is_not_rendered_has_no_characters() {
    let mut page = drawing("<g id=g display=none><text id=t>V</text></g><defs><text id=d>VV</text></defs><text id=v visibility=hidden>V<tspan display=none>VV</tspan></text>
        <tspan id=s>V</tspan><g id=u><text id=f requiredExtensions=x>V</text></g>");
    page.run("['t','s','f'].forEach(function(id){var e=$(id);if(e.getNumberOfChars()!==0)throw id;near(e.getComputedTextLength(),0);
            refused('IndexSizeError',function(){e.getStartPositionOfChar(0)});if(e.getCharNumAtPosition()!==-1)throw 'found '+id});
        near($('d').getComputedTextLength(),136);if($('v').getNumberOfChars()!==1)throw 'hidden';
        var made=make('text');made.textContent='V';if(made.getNumberOfChars()!==0)throw 'detached';$('svg').appendChild(made);near(made.getComputedTextLength(),68);
        $('g').removeAttribute('display');near($('t').getComputedTextLength(),68);
        $('svg').setAttribute('style','display:none');near(made.getComputedTextLength(),0);$('svg').removeAttribute('style');near(made.getComputedTextLength(),68);made.remove();near(made.getComputedTextLength(),0)");
}

#[test]
fn measures_follow_changes_of_the_page() {
    let mut page = Fixture::new("<!DOCTYPE html><title>t</title><style>.big{font-size:200px}</style><svg id=svg viewBox='0 0 40 20' width=400 height=200><g id=g font-size=10><text id=a>V</text><text id=b x=50%>VV</text></g></svg>
        <svg id=other width=300 height=100 font-size=10><text id=c x=50%>V</text><svg width=100 height=50><text id=n x=50%>V</text></svg></svg>", 2.);
    page.run("var a=$('a'),b=$('b'),c=$('c');near(a.getComputedTextLength(),6.8);near(b.getComputedTextLength(),13.6);point(b.getStartPositionOfChar(0),20,0);
        point(c.getStartPositionOfChar(0),150,0);point($('n').getStartPositionOfChar(0),50,0);near(b.getComputedTextLength(),13.6);
        a.textContent='VVV';near(a.getComputedTextLength(),20.4);$('g').setAttribute('font-size','20');near(b.getComputedTextLength(),27.2);
        a.setAttribute('class','big');near(a.getSubStringLength(0,1),136);a.removeAttribute('class');
        for(var x=0,i=0;i<20;i++){var label=make('text');label.setAttribute('x',x);label.textContent='VA';$('g').appendChild(label);point(label.getStartPositionOfChar(0),x,0);x+=label.getComputedTextLength()}near(x,544)");
}

#[test]
fn a_moving_text_is_measured_at_the_time_of_its_drawing() {
    let mut page = drawing("<text id=t x=10 y=100>V<set attributeName=x to=60 begin=5s /></text>");
    page.run("$('svg').pauseAnimations();$('svg').setCurrentTime(1);point($('t').getStartPositionOfChar(0),10,100);
        $('svg').setCurrentTime(6);point($('t').getStartPositionOfChar(0),60,100);point($('t').getStartPositionOfChar(0),60,100)");
}

#[test]
fn created_elements_take_their_text_before_and_after_they_join_the_page() {
    let mut page = drawing("<g id=g></g>");
    page.run("var g=$('g');function width(e,wanted){near(e.getComputedTextLength(),wanted)}
        var a=make('text');a.setAttribute('x',3);a.textContent='VA';if(a.textContent!=='VA'||a.firstChild.nodeType!==3||a.isConnected)throw 'text';width(g.appendChild(a),136);
        var b=make('text');b.appendChild(document.createTextNode('V'));var s=b.appendChild(make('tspan'));s.textContent='VV';g.appendChild(b);width(b,204);width(s,136);
        a.appendChild(s);width(b,68);width(a,264);a.textContent=null;width(a,0);if(s.parentNode!==null||s.textContent!=='VV')throw 'released';
        var c=b.cloneNode(true);if(c===b||c.textContent!=='V')throw 'clone';width(c,0);g.insertBefore(c,b);width(c,68);if(c.nextSibling!==b)throw 'order';
        var f=document.createDocumentFragment(),d=f.appendChild(make('text'));d.textContent='VVV';g.appendChild(f);width(d,204);if(f.childNodes.length)throw 'fragment'");
    page.run("var group=make('g');[['title','name'],['desc','more']].forEach(function(part){group.appendChild(make(part[0])).textContent=part[1]});
        var clip=make('clipPath'),label=make('text');clip.id='c';clip.appendChild(label).textContent='V';group.appendChild(clip);$('g').appendChild(group);width(label,68);
        if(document.title!=='t'||group.textContent!=='namemoreV'||$('c')!==clip)throw 'content '+document.title;
        var box=make('foreignObject'),p=document.createElement('p');p.textContent='html';box.appendChild(p);group.appendChild(box);if(p.parentNode!==box||!p.isConnected)throw 'html';
        ['script','iframe'].forEach(function(name){var made=group.appendChild(make(name));if(made.parentNode!==group||made.contentWindow!==undefined||made.src!==undefined)throw name})");
}

#[test]
fn points_belong_to_the_page_and_are_copied_as_points() {
    drawing("<text id=t x=10 y=100>V</text>").run("['DOMPoint','DOMPointReadOnly','SVGPoint','SVGRect'].forEach(function(name){var d=Object.getOwnPropertyDescriptor(window,name);
            if(d.enumerable||!d.writable||!d.configurable||d.value!==window[name])throw name});
        var all={start:$('t').getStartPositionOfChar(0),fixed:new DOMPointReadOnly(1,-0,NaN,4),box:$('t').getExtentOfChar(0)};all.again=all.start;
        var copy=structuredClone(all);point(copy.start,10,100);box(copy.box,10,10,68,110);
        if(copy.start===all.start||copy.again!==copy.start||!(copy.fixed instanceof DOMPointReadOnly)||copy.fixed instanceof DOMPoint)throw 'kinds';
        if(copy.fixed.x!==1||!Object.is(copy.fixed.y,-0)||!isNaN(copy.fixed.z)||copy.fixed.w!==4)throw 'numbers';
        copy.start.x=5;if(all.start.x!==10||$('t').getStartPositionOfChar(0).x!==10)throw 'live'");
}
