use super::*;
use std::time::Duration;

const PAGE: &str = "<!DOCTYPE html><title>t</title><svg id=svg><rect id=bar width=10 height=10><animate id=slide attributeName=x from=0 to=80 dur=8s begin=indefinite />
    <set id=paint attributeName=fill to=red begin='slide.begin+1s; bar.click+2s' end='bar.dblclick' /></rect><circle id=dot r=4 /><g id=group /></svg><p id=text>";

struct Fixture { doc: Document, forms: Forms, page: Page }

impl Fixture {
    fn new(markup: &str) -> Self {
        let mut doc = crate::html::parse(markup);
        doc.scripting_enabled = true;
        let forms = Forms::new(&doc);
        let mut fixture = Self { doc, forms, page: Page::for_test() };
        assert_eq!(fixture.page.start(&mut fixture.doc, &mut fixture.forms, &[]).errors, 0);
        fixture.run("var log=[];function $(id){return document.getElementById(id)}
            function refused(name,run){try{run()}catch(error){if(error.name!==name)throw 'refused with '+error.name+' '+error.message;return}throw 'not refused: '+name}
            function near(value,wanted){if(typeof value!=='number'||value<wanted||value>wanted+2)throw 'time '+value+' is not '+wanted}
            function hear(target,capture){['beginEvent','endEvent','repeatEvent'].forEach(function(name){
                target.addEventListener(name,function(event){log.push(event.target.id+':'+event.type+':'+event.detail)},!!capture)})}");
        fixture
    }
    fn eval(&mut self, source: &str) -> usize { self.page.console_eval(&mut self.doc, &mut self.forms, source).errors }
    fn run(&mut self, source: &str) { assert_eq!(self.eval(source), 0, "{}\n{source}", self.page.report()); }
    fn node(&self, id: &str) -> usize { (0..self.doc.nodes.len()).find(|&node| self.doc.attr(node, "id") == Some(id)).unwrap() }
    /// Let the clock of a drawing go on to a time, and run the events until then.
    fn pass(&mut self, id: &str, seconds: f64) {
        let start = Instant::now() - Duration::from_secs_f64(seconds);
        self.doc.svg_times.set_clock(self.node(id), crate::html::svg_time::Clock::new(start));
        // Whoever listened before has listened all the time.
        if let Some(since) = &mut self.page.state.svg_timelines.listened { *since = start; }
        self.poll();
    }
    fn poll(&mut self) {
        self.page.schedule_time_events(&mut self.doc, &mut self.forms);
        while self.page.state.svg_timelines.deadline().is_some_and(|due| due <= Instant::now()) {
            let outcome = self.page.poll_timer_at(&mut self.doc, &mut self.forms, Instant::now()).unwrap();
            assert_eq!(outcome.errors, 0, "{}", self.page.report());
        }
    }
    fn click(&mut self, id: &str, event: &str) {
        let target = node_handle(self.node(id));
        self.page.dispatch_to(&mut self.doc, &mut self.forms, target, event, true, true);
    }
    fn logged(&mut self, wanted: &str) { self.run(&format!("if(log.join(' ')!=='{wanted}')throw 'log: '+log.join(' ');log=[]")); }
}

#[test]
fn animation_elements_have_their_interfaces() {
    let mut page = Fixture::new(PAGE);
    page.run("var names={svg:'SVGSVGElement',g:'SVGGraphicsElement',animate:'SVGAnimateElement',set:'SVGSetElement',animateMotion:'SVGAnimateMotionElement',
            animateTransform:'SVGAnimateTransformElement',discard:'SVGDiscardElement',mask:'SVGElement'};
        for(var tag in names){var made=document.createElementNS('http://www.w3.org/2000/svg',tag);
            if(Object.getPrototypeOf(made)!==window[names[tag]].prototype||Object.prototype.toString.call(made)!=='[object '+names[tag]+']'||!(made instanceof SVGElement))throw tag;
            if(made instanceof SVGAnimationElement!==/^(set|animate|discard)/.test(tag))throw 'animation '+tag}
        for(var name in {SVGSVGElement:1,SVGAnimationElement:1,SVGSetElement:1,TimeEvent:1})refused('TypeError',function(){new window[name]});
        var P=SVGAnimationElement.prototype;
        ['targetElement','onbegin','onend','onrepeat'].forEach(function(name){var d=Object.getOwnPropertyDescriptor(P,name);
            if(!d.get||!d.enumerable||!d.configurable||!!d.set!==(name!=='targetElement'))throw name;refused('TypeError',function(){d.get.call($('dot'))})});
        var lengths={getStartTime:0,getCurrentTime:0,getSimpleDuration:0,beginElement:0,beginElementAt:1,endElement:0,endElementAt:1};
        for(var name in lengths){if(P[name].length!==lengths[name]||P[name].name!==name)throw name;refused('TypeError',function(){P[name].call($('svg'),1)})}
        ['pauseAnimations','unpauseAnimations','animationsPaused','getCurrentTime','setCurrentTime'].forEach(function(name){
            if(!Object.hasOwn(SVGSVGElement.prototype,name))throw name;refused('TypeError',function(){SVGSVGElement.prototype[name].call($('slide'),1)})});
        if('beginElement' in $('dot')||'pauseAnimations' in $('dot')||!('beginElement' in $('slide')))throw 'members';
        if($('slide').targetElement!==$('bar'))throw 'parent';$('slide').setAttribute('href','#dot');if($('slide').targetElement!==$('dot'))throw 'href';
        $('slide').setAttribute('href','#none');if($('slide').targetElement!==null)throw 'no target'");
}

#[test]
fn numbers_of_timing_calls_are_converted_and_checked() {
    let mut page = Fixture::new(PAGE);
    page.run("var slide=$('slide'),svg=$('svg');
        [NaN,Infinity,'x',undefined,1e39].forEach(function(value){refused('TypeError',function(){slide.beginElementAt(value)});
            refused('TypeError',function(){slide.endElementAt(value)});refused('TypeError',function(){svg.setCurrentTime(value)})});
        refused('TypeError',function(){slide.beginElementAt()});refused('InvalidStateError',function(){slide.getStartTime()});
        var calls=0;svg.setCurrentTime({valueOf:function(){calls++;return '2.5'}});near(svg.getCurrentTime(),2.5);if(calls!==1)throw 'conversion';
        svg.setCurrentTime(-3);near(svg.getCurrentTime(),0)");
}

#[test]
fn calls_begin_and_end_an_animation() {
    let mut page = Fixture::new(PAGE);
    page.pass("svg", 5.);
    page.run("var slide=$('slide'),paint=$('paint');near(slide.getCurrentTime(),5);
        if(slide.getSimpleDuration()!==8)throw 'duration';refused('NotSupportedError',function(){paint.getSimpleDuration()});
        refused('InvalidStateError',function(){slide.getStartTime()});if(slide.beginElement()!==undefined)throw 'result';
        near(slide.getStartTime(),5);near(paint.getStartTime(),6);slide.endElement();refused('InvalidStateError',function(){slide.getStartTime()});
        slide.beginElementAt(3);near(slide.getStartTime(),8);slide.endElementAt(-1)");
    page.pass("svg", 9.);
    page.run("near(slide.getStartTime(),8);slide.setAttribute('restart','whenNotActive');slide.beginElement();near(slide.getStartTime(),8);
        slide.setAttribute('restart','always');slide.beginElement();near(slide.getStartTime(),9)");
    let taken = page.doc.svg_times.given(page.node("slide"));
    assert_eq!((taken.begins.len(), taken.ends.len()), (3, 1), "a begin that restart forbids is not kept: {taken:?}");
}

#[test]
fn a_drawing_pauses_and_moves_to_a_time() {
    let mut page = Fixture::new(PAGE);
    page.pass("svg", 3.);
    page.run("var svg=$('svg');if(svg.animationsPaused())throw 'paused';svg.pauseAnimations();svg.pauseAnimations();if(!svg.animationsPaused())throw 'not paused';
        var time=svg.getCurrentTime();near(time,3);if(svg.getCurrentTime()!==time)throw 'moves';svg.setCurrentTime(20);if(svg.getCurrentTime()!==20)throw 'seek';
        svg.unpauseAnimations();if(svg.animationsPaused())throw 'still paused';near(svg.getCurrentTime(),20);
        var alone=document.createElementNS('http://www.w3.org/2000/svg','svg'),inner=alone.appendChild(document.createElementNS('http://www.w3.org/2000/svg','animate'));
        if(inner.getCurrentTime()!==0)throw 'no drawing';inner.beginElement();inner.endElement();refused('InvalidStateError',function(){inner.getStartTime()})");
}

#[test]
fn listeners_hear_begins_repeats_and_ends_in_order() {
    let mut page = Fixture::new("<!DOCTYPE html><svg id=svg><rect><animate id=a attributeName=x to=9 dur=1s repeatCount=3 begin=0.25 />
        <set id=b attributeName=y to=1 begin='a.repeat(2)' end='a.end+1s' onbegin=\"log.push('attribute '+(this===event.target))\" /></rect></svg>");
    page.run("hear($('a'));hear($('b'));document.addEventListener('beginEvent',function(){throw 'bubbled'});");
    page.pass("svg", 1.5);
    page.logged("a:beginEvent:0 a:repeatEvent:1");
    page.pass("svg", 2.5);
    page.run("if(log.shift()!=='a:repeatEvent:2'||log.shift()!=='attribute true')throw log.join(' ')");
    page.logged("b:beginEvent:0");
    page.pass("svg", 9.);
    page.logged("a:endEvent:0 b:endEvent:0");
    assert_eq!(page.page.state.svg_timelines.deadline(), None, "nothing is due after the last end");
}

#[test]
fn time_events_carry_their_window_and_reach_handlers() {
    let mut page = Fixture::new(PAGE);
    page.run("var slide=$('slide'),seen=[];slide.onbegin=function(event){seen.push(event);log.push('handler')};
        if(typeof slide.onbegin!=='function'||slide.onend!==null)throw 'handler';hear(document.body,true);slide.beginElement()");
    page.poll();
    page.logged("slide:beginEvent:0 handler");
    page.run("var event=seen[0];if(!(event instanceof TimeEvent)||Object.prototype.toString.call(event)!=='[object TimeEvent]'||event.view!==window||event.detail!==0||
        event.bubbles||event.cancelable||!event.isTrusted||event.target!==slide)throw 'event';refused('TypeError',function(){Object.getOwnPropertyDescriptor(TimeEvent.prototype,'detail').get.call(new Event('x'))});
        slide.onbegin=null;if(slide.onbegin!==null)throw 'removed';slide.onbegin=5;if(slide.onbegin!==null)throw 'number';slide.beginElement()");
    page.poll();
    page.run("if(log.indexOf('handler')>=0)throw 'handler stays'");
}

#[test]
fn a_seek_sends_no_events_for_the_skipped_time() {
    let mut page = Fixture::new("<!DOCTYPE html><svg id=svg><rect><set id=a attributeName=x to=9 begin=2 dur=1s /><set id=b attributeName=y to=9 begin=9 /></rect></svg>");
    page.run("hear($('a'));hear($('b'))");
    page.poll();
    page.run("$('svg').setCurrentTime(5)");
    page.poll();
    page.logged("");
    page.pass("svg", 9.5);
    page.logged("b:beginEvent:0");
    page.run("$('svg').setCurrentTime(1)");
    page.pass("svg", 2.5);
    page.logged("a:beginEvent:0");
}

#[test]
fn nothing_is_scheduled_without_a_listener() {
    let mut page = Fixture::new("<!DOCTYPE html><svg id=svg><rect><animate id=a attributeName=x to=9 dur=1s repeatCount=indefinite /></rect></svg>");
    page.run("$('a').beginElement();$('svg').addEventListener('click',function(){})");
    page.poll();
    assert_eq!(page.page.state.svg_timelines.deadline(), None);
    page.pass("svg", 2.5);
    page.run("hear($('a'))");
    page.poll();
    page.logged("");
    assert!(page.page.state.svg_timelines.deadline().is_some(), "the next repeat is due");
}

#[test]
fn events_begin_and_end_an_animation() {
    let mut page = Fixture::new(PAGE);
    page.pass("svg", 4.);
    page.click("bar", "dblclick");
    assert_eq!(page.doc.svg_times.given(page.node("paint")), Default::default(), "an end by an event needs an interval");
    page.click("bar", "click");
    page.run("var paint=$('paint');near(paint.getStartTime(),6)");
    page.pass("svg", 6.5);
    page.click("bar", "dblclick");
    page.run("refused('InvalidStateError',function(){paint.getStartTime()});
        $('bar').dispatchEvent(new Event('click'));near(paint.getStartTime(),8.5);
        var own=document.createElementNS('http://www.w3.org/2000/svg','set');own.setAttribute('begin','ping');own.setAttribute('href','#group');$('svg').appendChild(own);
        $('bar').dispatchEvent(new Event('ping',{bubbles:true}));refused('InvalidStateError',function(){own.getStartTime()});
        $('group').dispatchEvent(new Event('ping'));near(own.getStartTime(),6.5)");
}

#[test]
fn a_stopped_event_begins_nothing_above() {
    let mut page = Fixture::new("<!DOCTYPE html><svg id=svg><g id=group><rect id=bar width=9 height=9 /></g><set id=a href=#bar attributeName=x to=1 begin=group.click /></svg>");
    page.run("$('bar').addEventListener('click',function(event){if(window.stop_it)event.stopPropagation()});window.stop_it=true");
    page.click("bar", "click");
    page.run("$('bar').dispatchEvent(new Event('click',{bubbles:true}));refused('InvalidStateError',function(){$('a').getStartTime()});stop_it=false");
    page.run("$('a').onbegin=function(){log.push('begins')}");
    page.click("bar", "click");
    page.poll();
    page.run("near($('a').getStartTime(),0);if(log.join()!=='begins')throw 'event'");
}

#[test]
fn a_changed_or_removed_animation_keeps_what_it_was_given() {
    let mut page = Fixture::new(PAGE);
    page.run("hear($('slide'));$('slide').beginElement()");
    page.poll();
    page.logged("slide:beginEvent:0");
    page.run("$('slide').setAttribute('to','40');$('dot').setAttribute('r','5')");
    page.poll();
    page.logged("");
    page.run("near($('slide').getStartTime(),0);var slide=$('slide');slide.remove();refused('InvalidStateError',function(){slide.getStartTime()});$('bar').appendChild(slide);near(slide.getStartTime(),0)");
}
#[test]
fn created_and_parsed_animations_are_the_same() {
    let mut page = Fixture::new("<!DOCTYPE html><svg id=svg><g id=group /><g id=empty /></svg>");
    page.run("var made=document.createElementNS('http://www.w3.org/2000/svg','animate');made.id='made';made.setAttribute('begin','indefinite');made.setAttribute('dur','2s');
        hear(document,true);$('group').appendChild(made);made.beginElement();if(made.getSimpleDuration()!==2||made.targetElement!==$('group'))throw 'made';
        $('empty').innerHTML='<set id=parsed attributeName=x to=1 begin=indefinite />';if(!($('parsed') instanceof SVGSetElement))throw 'parsed';
        $('parsed').beginElement();var copy=$('parsed').cloneNode();copy.id='copy';$('svg').appendChild(copy);if(!(copy instanceof SVGSetElement))throw 'copy';copy.beginElement()");
    page.poll();
    page.logged("made:beginEvent:0 parsed:beginEvent:0 copy:beginEvent:0");
}

#[test]
fn scripts_see_what_a_key_begins_and_ends() {
    let mut page = Fixture::new("<!DOCTYPE html><svg id=svg><set id=a begin='accessKey(a)+1s' end='accessKey(e)' /><set id=b begin='a.begin' dur=1s /></svg><input id=field>");
    let press = |page: &mut Fixture, key: &str| page.doc.press_animation_key(&KeyboardInput { down: true, key: key.into(), ..Default::default() });
    page.run("hear($('a'));hear($('b'));refused('InvalidStateError',function(){$('a').getStartTime()})");
    page.pass("svg", 5.);
    assert!(!press(&mut page, "b"));
    page.run("refused('InvalidStateError',function(){$('a').getStartTime()})");
    assert!(press(&mut page, "a"));
    page.run("near($('a').getStartTime(),6);near($('b').getStartTime(),6)");
    page.pass("svg", 9.);
    page.logged("a:beginEvent:0 b:beginEvent:0 b:endEvent:0");
    assert!(press(&mut page, "e"));
    page.poll();
    page.logged("a:endEvent:0");
    // A script that changes the clock after a key keeps what the key gave.
    assert!(press(&mut page, "a"));
    page.run("$('svg').pauseAnimations();near($('a').getStartTime(),10)");
}

#[test]
fn an_animation_begins_and_ends_at_a_date() {
    let mut page = Fixture::new("<!DOCTYPE html><svg id=svg><set id=a /><set id=b /><set id=c /><set id=d /></svg>");
    page.run("function at(seconds){return 'wallclock('+new Date(Date.now()+seconds*1000).toISOString()+')'}
        $('a').setAttribute('begin',at(100));$('a').setAttribute('end',at(200));$('b').setAttribute('begin',at(-100));
        $('c').setAttribute('begin',at(-100));$('c').setAttribute('dur','50s');$('d').setAttribute('begin','wallclock(nothing)');
        hear($('svg'),true);near($('a').getStartTime(),98);near($('b').getStartTime(),-102);
        refused('InvalidStateError',function(){$('c').getStartTime()});refused('InvalidStateError',function(){$('d').getStartTime()});
        $('svg').setCurrentTime(150)");
    page.poll();
    page.run("near($('a').getStartTime(),98);$('svg').setCurrentTime(0);near($('a').getStartTime(),98);log=[]");
    // The clock reaches a date while the page waits.
    let mut page = Fixture::new("<!DOCTYPE html><svg id=svg><set id=a /></svg>");
    page.run("hear($('a'));$('a').setAttribute('begin','wallclock('+new Date(Date.now()+400).toISOString()+')')");
    page.poll();
    page.logged("");
    let end = Instant::now() + Duration::from_secs(20);
    while page.eval("if(!log.length)throw 'waiting'") != 0 {
        assert!(Instant::now() < end, "{}", page.page.report());
        std::thread::sleep(Duration::from_millis(20));
        page.poll();
    }
    page.logged("a:beginEvent:0");
}
