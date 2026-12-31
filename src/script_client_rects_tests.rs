use super::*;
use crate::script_geometry::Geometry;

struct Fixture { doc: Document, forms: Forms, page: Page }

impl Fixture {
    fn new(markup: &str, zoom: f32) -> Self { Self::with_fonts(markup, zoom, &crate::fonts::Book::empty()) }

    fn with_fonts(markup: &str, zoom: f32, fonts: &crate::fonts::Book) -> Self {
        let mut doc = crate::html::parse(&format!("<!DOCTYPE html><title>t</title><body style='margin:0'>{markup}"));
        doc.scripting_enabled = true;
        let forms = Forms::new(&doc);
        let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
        page.set_geometry(Geometry::new(800, 600, zoom, &HashMap::new(), HashMap::new(), fonts));
        let mut fixture = Self { doc, forms, page };
        assert_eq!(fixture.page.start(&mut fixture.doc, &mut fixture.forms, &[]).errors, 0);
        fixture
    }
}

impl Fixture {
    fn run(&mut self, source: &str) -> String {
        let before = self.page.error_count();
        self.page.console_eval(&mut self.doc, &mut self.forms, &format!("document.title=String((function(){{{source}}})())"));
        assert_eq!(self.page.error_count(), before, "{}: {source}", self.page.report());
        self.doc.title.clone()
    }
}

/// Short forms for the tests: `at` is the element with an identifier, `list`
/// writes rectangles, `text` makes a range in a text node.
const TOOLS: &str = "var at=function(id){return document.getElementById(id)},one=function(r){return [r.x,r.y,r.width,r.height].join()},
list=function(rects){return Array.from(rects).map(one).join(' ')},text=function(node,from,to){var r=document.createRange();r.setStart(node,from);r.setEnd(node,to);return r};";

fn measured(markup: &str, zoom: f32, source: &str) -> String { Fixture::new(markup, zoom).run(&format!("{TOOLS}{source}")) }

fn holds(markup: &str, zoom: f32, source: &str) {
    assert_eq!(measured(markup, zoom, &format!("var wrong=[],is=function(what,a,b){{if(a!==b)wrong.push(what+': '+a+' is not '+b)}};{source};return wrong.join('; ')")), "", "zoom {zoom}");
}

#[test]
fn every_displayed_element_can_be_measured() {
    for body in ["<span id=x></span>", "a<span id=x></span>b", "<p>a<br id=x>b", "<table><caption id=x>c</caption><tr><td>a", "<table><colgroup id=x><col><tr><td>a", "<table><col id=x><tr><td>a", "<table><tbody id=x><tr><td>a",
        "<table><tbody id=x></table>", "<table><tr id=x></table>", "<table><tr id=x><td>a", "<svg><rect id=x width=5 height=5></svg>", "<svg><text id=x>a</text></svg>", "<select><option id=x>a</select>", "<button><b id=x>a</b></button>", "<label id=x></label>",
        "<a id=x href=q></a>", "<i id=x> </i>", "<progress id=x></progress>", "<wbr id=x>", "<svg><g id=x></g></svg>", "<svg><defs id=x></defs></svg>", "<audio id=x controls></audio>", "<embed id=x>", "<unknown-tag id=x></unknown-tag>", "<div hidden><b id=x>a", "<math><mi id=x>a</mi></math>"] {
        holds(body, 1., "var e=at('x'),rects=e.getClientRects(),r=e.getBoundingClientRect();is('kind',rects instanceof DOMRectList,true);if(rects.length===1)is('one',one(r),one(rects[0]));is('zero',rects.length>0||one(r)==='0,0,0,0',true)");
    }
}

#[test]
fn an_inline_element_has_one_rectangle_for_each_line() {
    for zoom in [1., 1.5] {
        holds("<div style='width:300px'>aa <span id=x style='padding:2px 5px 3px 7px;border:1px solid'>one<br>two two<br><b id=y>three</b></span> bb</div>", zoom, "
            var rects=at('x').getClientRects(),r=at('x').getBoundingClientRect(),inner=at('y').getClientRects();
            is('lines',rects.length,3);
            is('order',rects[0].top<rects[1].top&&rects[1].top<rects[2].top,true);
            is('left',rects[0].left>rects[1].left,true);
            is('around',one(r),[Math.min(rects[0].left,rects[1].left,rects[2].left),rects[0].top,r.width,rects[2].bottom-rects[0].top].join());
            is('inner',inner.length,1);
            is('edge',Math.abs(rects[2].right-inner[0].right-6)<=.7,true);
            is('no edge',Math.abs(rects[2].left-inner[0].left)<=.7,true)");
    }
}

#[test]
fn a_block_in_an_inline_element_stands_between_its_lines() {
    holds("<div style='width:200px'><span id=x>before<div id=block style='width:120px;height:30px;padding:4px'>block</div>after</span></div>", 1., "
        var rects=at('x').getClientRects();is('count',rects.length,3);is('block',one(rects[1]),one(at('block').getBoundingClientRect()));is('size',rects[1].width+','+rects[1].height,'128,38');
        is('after',rects[2].top>=rects[1].bottom,true)");
    // What an inline block holds belongs to that box alone.
    holds("<span id=x>a<b id=box style='display:inline-block;width:50px;height:40px'>one<br>two<br>three<br>four</b></span>", 1., "
        var rects=at('x').getClientRects();is('count',rects.length,1);is('right',rects[0].right,at('box').getBoundingClientRect().right)");
}

#[test]
fn an_element_without_content_stands_in_its_line() {
    holds("<div id=box style='position:absolute;left:20px;top:30px;width:200px'>ab <span id=x></span>cd<i id=y></i><br id=br>e</div>", 1., "
        var node=at('box').firstChild,cd=at('x').nextSibling,x=at('x').getBoundingClientRect(),y=at('y').getBoundingClientRect(),br=at('br').getBoundingClientRect();
        var before=text(cd,0,0).getBoundingClientRect(),behind=text(cd,2,2).getBoundingClientRect();
        is('width',x.width+y.width+br.width,0);is('height',x.height,before.height);is('left',x.left,before.left);is('top',x.top,before.top);
        is('behind',y.left+','+y.top,behind.left+','+behind.top);is('break',br.left,behind.left)");
    // Alignment, an inline block around it and a later shift move it.
    holds("<div style='width:200px;text-align:right'>ab<span id=x></span></div><div style='width:200px;text-align:center'><span id=empty></span></div>", 1., "
        is('right',at('x').getBoundingClientRect().left,200);is('center',at('empty').getBoundingClientRect().left,100)");
    holds("<div style='display:flex;justify-content:flex-end;width:200px'><div style='position:relative;left:-10px'>ab<b style='display:inline-block'>cd<span id=x></span></b></div></div>", 1., "
        is('shifted',at('x').getBoundingClientRect().left,190)");
    holds("<table style='border-spacing:0'><tr><td style='padding:0;height:100px'>ab<span id=x></span></table>", 1., "
        var node=at('x').previousSibling;is('cell',at('x').getBoundingClientRect().top,text(node,0,1).getBoundingClientRect().top)");
}

#[test]
fn rows_groups_and_columns_surround_their_cells() {
    holds("<table id=t style='border-spacing:4px'><colgroup id=g><col id=c1><col id=c2><colgroup id=rest span=1><thead id=head><tr id=r0><td style='width:40px;height:20px;padding:0'><td style='width:50px;padding:0'><td style='width:30px;padding:0'>
        <tbody id=body><tr id=r1><td id=a style='height:10px;padding:0'><td id=b><tr id=r2><td style='height:12px;padding:0'></table>", 1., "
        var r=function(id){return at(id).getBoundingClientRect()};
        is('row',r('r1').height,r('a').height);is('group top',r('body').top,r('r1').top);is('group bottom',r('body').bottom,r('r2').bottom);is('gap',r('r2').top-r('r1').bottom,4);
        is('head',one(r('head')),one(r('r0')));is('column',r('c2').left+','+r('c2').width,r('b').left+','+r('b').width);is('column height',r('c1').top+','+r('c1').bottom,r('r0').top+','+r('r2').bottom);
        is('column group',r('g').left+','+r('g').right,r('c1').left+','+r('c2').right);is('last',r('rest').left,r('b').right+4)");
}

#[test]
fn a_range_measures_the_characters_that_the_page_shows() {
    for zoom in [1., 2.] {
        holds("<p id=p style='margin:0;width:400px'>  one \n two&nbsp;x </p>", zoom, "
            var node=at('p').firstChild,whole=text(node,0,node.length).getBoundingClientRect(),near=function(a,b){return Math.abs(a-b)<=1};
            is('one line',text(node,0,node.length).getClientRects().length,1);
            var a=text(node,2,3).getBoundingClientRect(),ne=text(node,3,5).getBoundingClientRect(),gap=text(node,5,8).getBoundingClientRect(),two=text(node,8,11).getBoundingClientRect();
            is('start',a.left,whole.left);is('next',ne.left,a.right);is('gap',gap.left,ne.right);is('space',gap.width>0,true);is('second',two.left,gap.right);
            is('caret',one(text(node,8,8).getBoundingClientRect()),[two.left,two.top,0,two.height].join());is('height',a.height,whole.height);is('end',near(whole.right,text(node,12,13).getBoundingClientRect().right),true)");
    }
    // Wrapped text has one rectangle for each line.
    holds("<p id=p style='margin:0;width:1px'>one two three</p>", 1., "
        var node=at('p').firstChild,rects=text(node,1,13).getClientRects();is('lines',rects.length,3);is('line',one(rects[1]),one(text(node,4,7).getBoundingClientRect()));
        is('top',rects[2].top>rects[1].top&&rects[2].left===0,true);is('first',rects[0].left,text(node,1,1).getBoundingClientRect().left)");
    holds("<p id=p style='text-transform:uppercase'>stra\u{df}e</p>", 1., "
        var node=at('p').firstChild,s=text(node,4,5).getBoundingClientRect(),e=text(node,5,6).getBoundingClientRect();is('two letters',s.right,e.left)");
    holds("<pre id=p>a  b\nc</pre>", 1., "
        var node=at('p').firstChild;is('spaces',text(node,3,4).getBoundingClientRect().left-text(node,0,1).getBoundingClientRect().left,text(node,1,3).getBoundingClientRect().right-text(node,0,1).getBoundingClientRect().left);
        is('next line',text(node,5,6).getBoundingClientRect().left,text(node,0,1).getBoundingClientRect().left)");
}

#[test]
fn a_range_lists_elements_and_texts_in_document_order() {
    holds("<div id=d>ab<b id=b>cd<i id=i>ef</i></b>gh</div><p id=q>x</p>", 1., "
        var r=document.createRange();r.selectNodeContents(at('d'));var b=at('b'),rects=list(r.getClientRects());
        is('contents',rects,[text(at('d').firstChild,0,2),b,text(b.firstChild,0,2),text(at('i').firstChild,0,2),text(at('d').lastChild,0,2)].map(function(x){return one(x.getBoundingClientRect())}).join(' '));
        r.setStart(b.firstChild,1);r.setEnd(at('i').firstChild,1);
        is('partly',list(r.getClientRects()),[text(b.firstChild,1,2),text(at('i').firstChild,0,1)].map(function(x){return one(x.getBoundingClientRect())}).join(' '));
        r.setStart(at('d'),1);r.setEnd(at('d'),2);is('element',r.getClientRects().length,3);is('its first',one(r.getClientRects()[0]),one(b.getBoundingClientRect()));
        r.setEnd(at('d'),1);is('empty',r.getClientRects().length,0);is('nothing',one(r.getBoundingClientRect()),'0,0,0,0');
        r.selectNode(at('q'));var q=at('q').getBoundingClientRect();is('block',one(r.getBoundingClientRect()),one(q));
        r.setStart(at('d').lastChild,1);is('around',one(r.getBoundingClientRect()),[q.left,text(at('d').lastChild,1,2).getBoundingClientRect().top,q.width,q.bottom-text(at('d').lastChild,1,2).getBoundingClientRect().top].join());
        var loose=document.createElement('p');loose.textContent='abc';is('disconnected',text(loose.firstChild,0,2).getClientRects().length,0);
        var other=document.implementation.createHTMLDocument('');other.body.textContent='abc';var o=other.createRange();o.selectNodeContents(other.body);is('other document',o.getClientRects().length,0)");
    holds("<math><mi id=x>x</mi><mo>+</mo><mn id=n>12</mn></math>", 1., "
        var x=text(at('x').firstChild,0,1).getBoundingClientRect(),n=at('n').firstChild,two=text(n,1,2).getBoundingClientRect();
        is('formula',x.width>0&&two.width>0&&two.left>x.right&&text(n,0,1).getBoundingClientRect().right===two.left,true)");
}

#[test]
fn elements_of_a_drawing_have_the_box_around_their_shape() {
    for zoom in [1., 2.] {
        holds("<svg id=s style='position:absolute;left:10px;top:20px' width=200 height=100 viewBox='0 0 100 50'><g id=g transform='translate(5 5)'><rect id=r x=10 y=10 width=20 height=10 stroke='#000' stroke-width=4 /></g>
            <rect id=turned x=40 y=20 width=10 height=10 transform='rotate(90 40 20)'/><defs><rect id=hidden width=5 height=5 /></defs><foreignObject x=0 y=0 width=40 height=20><p id=page style='margin:0;width:30px;height:10px'></p></foreignObject></svg>", zoom, "
            var near=function(what,id,want){var r=at(id).getBoundingClientRect(),got=[r.x,r.y,r.width,r.height];is(what,got.every(function(v,i){return Math.abs(v-want[i])<.01}),true);if(at(id).getClientRects().length!==1)wrong.push(what+' has no list')};
            near('shape','r',[40,50,40,20]);near('group','g',[40,50,40,20]);near('turned','turned',[70,60,20,20]);near('page content','page',[10,20,60,20]);
            is('not drawn',at('hidden').getClientRects().length,0)");
    }
}

#[test]
fn returned_rectangles_are_snapshots_and_later_calls_follow_the_page() {
    holds("<div id=scroller style='height:50px;width:300px;overflow:auto'><div style='height:20px'></div><span id=x>one<br>two</span><div style='height:500px'></div></div>
        <div id=moved style='width:80px;height:10px;transform:translate(15px,5px)'><span id=in>in</span></div><div id=none style='display:none'>n</div>", 1., "
        var x=at('x'),node=x.firstChild,old=x.getClientRects(),bounds=x.getBoundingClientRect(),letters=text(node,1,2),letter=letters.getBoundingClientRect(),kept=list(old),first=old[0];
        at('scroller').scrollTop=13;
        is('old list',list(old),kept);is('same object',old[0]===first,true);is('scrolled',x.getClientRects()[1].top,old[1].top-13);is('scrolled box',x.getBoundingClientRect().top,bounds.top-13);is('scrolled letter',letters.getBoundingClientRect().top,letter.top-13);
        at('scroller').style.marginTop='7px';is('laid out',letters.getBoundingClientRect().top,letter.top-6);is('old letter',letter.top,old[0].top);
        node.data='wone';is('text',text(node,0,4).getBoundingClientRect().width>bounds.width,true);
        var m=at('moved').getBoundingClientRect();is('moved',m.left,15);is('moved text',text(at('in').firstChild,0,1).getBoundingClientRect().left,15);is('moved inline',at('in').getClientRects()[0].left,15);
        is('no box',at('none').getClientRects().length,0);first.x=99;is('changeable',old[0].x,99);is('others',x.getClientRects()[0].x!==99,true)");
}

#[test]
fn a_rectangle_list_is_an_indexed_object_that_pages_cannot_change() {
    holds("<span id=x>one<br>two</span>", 1., r#"
        (function(){'use strict';
        var x=at('x'),l=x.getClientRects(),fails=function(what,run,name){try{run()}catch(e){if(!(e instanceof TypeError))wrong.push(what+' throws '+e);return}wrong.push(what+' does not throw')};
        is('new list',x.getClientRects()===l,false);is('length',l.length,2);is('item',l.item(1)===l[1],true);is('wrapped',l.item(4294967297)===l[1],true);is('behind',l.item(2),null);is('missing',l[2],undefined);
        is('keys',Object.keys(l).join(),'0,1');is('in','1' in l&&!('2' in l),true);is('text',String(l),'[object DOMRectList]');is('spread',[...l].length,2);is('iterator',DOMRectList.prototype[Symbol.iterator]===Array.prototype[Symbol.iterator],true);
        is('members',l[0] instanceof DOMRect,true);var d=Object.getOwnPropertyDescriptor(l,'0');is('descriptor',[d.writable,d.enumerable,d.configurable].join(),'false,true,true');
        fails('assignment',function(){l[0]=1});fails('addition',function(){l[5]=1});fails('removal',function(){delete l[0]});fails('definition',function(){Object.defineProperty(l,'0',{value:1})});fails('length',function(){l.length=0});
        fails('array method',function(){Array.prototype.pop.call(l)});is('unchanged',l.length+','+(l[0] instanceof DOMRect),'2,true');is('reflect',Reflect.deleteProperty(l,'1')||Reflect.set(l,'7',1),false);is('no element',delete l[5],true);
        fails('constructor',function(){new DOMRectList});fails('call',function(){DOMRectList()});fails('receiver',function(){DOMRectList.prototype.item.call({},0)});fails('argument',function(){l.item()});fails('range receiver',function(){Range.prototype.getClientRects.call(x)});
        try{structuredClone(l);wrong.push('cloned')}catch(e){is('clone',e.name,'DataCloneError')}
        l.name='kept';is('other names',l.name,'kept');is('arity',Element.prototype.getClientRects.length+Range.prototype.getBoundingClientRect.length,0)})()"#);
}

/// https://www.w3.org/TR/css-writing-modes-4/#text-combine-upright
#[test]
fn texts_that_share_the_room_of_a_letter_keep_their_own_characters() {
    let mut book = crate::fonts::Book::empty();
    let font = crate::font::tests::fixture_font_with(&[(0x31, 2), (0x32, 3), (0x33, 2), (0x34, 3), (0x65e5, 3), (0xa0, 1)], Vec::new());
    book.add("Own".into(), 400, false, std::sync::Arc::new(crate::font::Font::parse(&font).unwrap())).unwrap();
    for (value, parts) in [("digits 2", ["\u{65e5}1", "2\u{65e5}", "3"]), ("digits 4", ["1", "23", "4\u{65e5}"]), ("all", ["1", "2", "3"]), ("all", [" 1", " ", "2 "])] {
        for zoom in [1., 1.5] {
            let mut fixture = Fixture::with_fonts(&format!("<div id=a style='writing-mode:vertical-rl;font:40px/40px Own;text-combine-upright:{value}'></div>"), zoom, &book);
            // The same characters in one text and in three.
            let own = fixture.run(&format!(r#"{TOOLS}var parts={parts:?},wrong=[],a=at('a'),
                measure=function(){{return parts.map(function(part,index){{var before=parts.slice(0,index).join('').length,node=a.childNodes[a.childNodes.length===1?0:index],from=a.childNodes.length===1?before:0;
                    return part.split('').map(function(_,at){{return list(text(node,from+at,from+at+1).getClientRects())}}).join('/')}}).join('|')}};
                a.textContent=parts.join('');var whole=measure();a.textContent='';parts.forEach(function(part){{a.append(part)}});var three=measure();
                return whole===three&&/\d/.test(whole)?'same':whole+' is not '+three"#));
            assert_eq!(own, "same", "{value} {parts:?} {zoom}");
        }
    }
}
