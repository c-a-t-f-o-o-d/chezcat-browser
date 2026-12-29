//! A script that moves to a fragment finds the move done.
use super::*;

const STYLE: &str = "<!doctype html><style>body{margin:0}p{margin:0;height:1000px}div,button,i{display:block;margin:0;height:40px;width:100px}:target{width:200px}</style>";
const START: &str = "https://site.test/page?q=1";

struct Shown { doc: Document, forms: Forms, page: Page }

impl Shown {
    fn at(address: &str, body: &str) -> Self {
        let mut doc = crate::html::parse(&format!("{STYLE}<body>{body}"));
        doc.scripting_enabled = true;
        let mut forms = Forms::new(&doc);
        let mut page = Page::new();
        page.set_location(&crate::navigation::address(address, &Location::home()).unwrap());
        page.set_history_context(HistoryData::Number(7.0), true, 1);
        page.set_geometry(crate::script_geometry::Geometry::new(400, 300, 1.0, &HashMap::new(), HashMap::new(), &crate::fonts::Book::empty()));
        assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0, "{}", page.report());
        page.finish_loading(&mut doc, &mut forms);
        let mut shown = Self { doc, forms, page };
        shown.eval("var log=[];function by(id){return document.getElementById(id)}function note(x){log.push(x)}\
            function is(a,b,what){if(a!==b)throw new Error(what+': '+a+' is not '+b)}\
            function told(){var all=log.join(' ');log=[];return all}\
            function hash(e){note('hashchange '+e.oldURL.split('#')[1]+' '+e.newURL.split('#')[1])}addEventListener('hashchange',hash);\
            function moved(){return [location.hash,document.querySelector(':target')&&document.querySelector(':target').id,Math.round(scrollY),document.activeElement.id].join(' ')}");
        shown
    }

    fn open(body: &str) -> Self { Self::at(START, body) }

    fn run(&mut self, source: &str) -> Outcome { self.page.console_eval(&mut self.doc, &mut self.forms, source) }

    fn eval(&mut self, source: &str) {
        let outcome = self.run(source);
        assert_eq!(outcome.errors, 0, "{source}\n{}", self.page.report());
    }

    /// Run the tasks that wait.
    fn tasks(&mut self) {
        for _ in 0..40 {
            let Some(due) = self.page.next_queued_timer_deadline() else { return };
            let _ = self.page.poll_timer_at(&mut self.doc, &mut self.forms, due);
        }
    }
}

const TARGETS: &str = "<i tabindex=0 id=before>0</i><p></p><div id=one>1</div><i tabindex=0 id=two>2</i><p></p><div id='a b'>3</div><p></p>";

#[test]
fn every_member_moves_before_the_next_statement() {
    for member in ["location.hash='one'", "location.hash='#one'", "location.href='#one'", "location='#one'", "document.location='#one'", "location.assign('#one')", "location.href='https://site.test/page?q=1#one'", "location.replace('#one')", "location['ha'+'sh']='one'", "location.hash+='one'"] {
        let mut shown = Shown::open(TARGETS);
        let entries = if member.contains("replace") { 1 } else { 2 };
        shown.eval(&format!("is(history.state,7,'state before');is(by('one').offsetWidth,100,'width before');{member};is(moved(),'#one one 1040 ','moved');\
            is(by('one').offsetWidth,200,'width');is(document.URL,location.href,'URL');is(history.length,{entries},'length');is(history.state,null,'state');is(told(),'','events');"));
        assert!(!shown.page.has_navigation_request(), "{member}");
        shown.tasks();
        shown.eval("is(told(),'hashchange undefined one','later');");
    }
}

#[test]
fn a_target_with_a_place_for_the_focus_gets_it() {
    let mut shown = Shown::open(TARGETS);
    shown.eval("by('before').focus();['focus','blur','focusin','focusout'].forEach(function(name){document.addEventListener(name,function(e){note(name+' '+e.target.id+' '+Math.round(scrollY))},true)});\
        location.hash='two';is(moved(),'#two two 1080 two','to a button');is(told(),'blur before 1080 focusout before 1080 focus two 1080 focusin two 1080','events');\
        location.hash='one';is(moved(),'#one one 1040 ','to a block');is(told(),'blur two 1040 focusout two 1040','the document has the focus');\
        location.hash='one';is(told(),'','the same again');");
    let node = shown.doc.fragment_focus_start.get().unwrap();
    assert_eq!(shown.doc.attr(node, "id"), Some("one"));
}

#[test]
fn the_place_follows_scroll_margin_and_boxes_that_scroll() {
    let mut shown = Shown::open("<p></p><section id=box style='height:100px;overflow:auto'><p></p><div id=in style='scroll-margin-top:30px'>1</div><p></p></section><p></p>");
    shown.eval("location.hash='in';is(Math.round(by('box').scrollTop),970,'box');is(Math.round(by('in').getBoundingClientRect().top)>=30,true,'below the edge: '+by('in').getBoundingClientRect().top);is(scrollY>0,true,'page');");
}

#[test]
fn addresses_name_their_target_as_links_do() {
    let mut shown = Shown::open(TARGETS);
    shown.eval("location.hash='a%20b';is(moved(),'#a%20b a b 2120 ','escaped');location.hash='nowhere';is(moved(),'#nowhere  2120 ','missing');\
        location.hash='one';location.hash='';is(location.href,'https://site.test/page?q=1#','empty');is(moved(),'  0 ','top');\
        location.hash='one';location.hash='ToP';is(moved(),'#ToP  0 ','word');is(history.length,7,'entries');");
    assert!(shown.doc.fragment_target.get().is_none());
}

#[test]
fn events_and_changes_come_in_the_order_of_the_standard() {
    let mut shown = Shown::open("<button id=before>0</button><p></p><details id=outer><summary>s</summary><section id=hidden hidden=until-found><details id=inner><summary>t</summary><button id=in>x</button></details></section></details><p></p>");
    shown.eval("function state(){return location.hash+(document.querySelector(':target')?'+':'-')+(by('inner').open?'i':'')+(by('hidden').hidden?'':'h')+(by('outer').open?'o':'')+(scrollY>0?'s':'')}\
        onpopstate=function(e){note('popstate '+e.state+' '+state()+' '+e.isTrusted)};\
        document.addEventListener('beforematch',function(e){note('beforematch '+e.target.id+' '+state()+' '+e.isTrusted)});\
        document.addEventListener('focus',function(e){note('focus '+e.target.id+' '+state())},true);\
        document.addEventListener('toggle',function(e){note('toggle '+e.target.id)},true);\
        new MutationObserver(function(list){note('records '+list.map(function(r){return r.target.id+'.'+r.attributeName}).join())}).observe(document,{subtree:true,attributes:true});\
        location.hash='in';note('script '+state());");
    shown.tasks();
    shown.eval("is(told(),'popstate null #in- true beforematch hidden #in+i true focus in #in+ihos script #in+ihos records inner.open,hidden.hidden,outer.open hashchange undefined in toggle inner toggle outer','order');");
}

#[test]
fn listeners_that_change_the_page_have_the_last_word() {
    let body = "<section id=far hidden=until-found><section id=near hidden=until-found><button id=in>x</button></section></section><p></p><div id=one>1</div><p></p>";
    // The rest of the hidden ancestors stay hidden.
    let mut shown = Shown::open(body);
    shown.eval("by('near').addEventListener('beforematch',function(){this.hidden=false});by('far').addEventListener('beforematch',function(e){if(e.target===this)note('far')});\
        location.hash='in';is(told(),'','no second event');is(by('far').getAttribute('hidden'),'until-found','far');is(document.querySelector(':target').id,'in','target');");
    let mut shown = Shown::open(body);
    shown.eval("by('near').addEventListener('beforematch',function(){this.remove()});location.hash='in';is(by('far').getAttribute('hidden'),'until-found','removed');is(document.activeElement,document.body,'focus');");
    // The move goes to the address of the document, not to the one of the call.
    let mut shown = Shown::open(body);
    shown.eval("onpopstate=function(){onpopstate=null;note('first '+location.hash);location.hash='one';note('inner '+moved())};location.hash='in';is(moved(),'#one one 1000 ','outer');\
        is(by('near').getAttribute('hidden'),'until-found','untouched');is(history.length,3,'entries');");
    shown.tasks();
    shown.eval("is(told(),'first #in inner #one one 1000  hashchange in one hashchange undefined in','tasks');");
    // An error of a listener is reported and stops nothing.
    let mut shown = Shown::open(body);
    let outcome = shown.run("onpopstate=function(){throw new Error('listener')};location.hash='one';note(moved());");
    assert_eq!(outcome.errors, 1);
    shown.eval("is(told(),'#one one 1000 ','after an error');");
}

#[test]
fn a_listener_that_never_stops_moving_ends_with_an_error() {
    let mut shown = Shown::open(TARGETS);
    let outcome = shown.run("var n=0;onpopstate=function(){location.hash='n'+(++n)};location.hash='one';");
    assert!(outcome.errors > 0, "{}", shown.page.report());
    let mut shown = Shown::open(TARGETS);
    shown.eval("for(var i=0;i<200;i++)location.hash='n'+i;location.hash='one';is(moved(),'#one one 1040 ','many moves');");
}

#[test]
fn the_same_address_replaces_its_entry() {
    let mut shown = Shown::at("https://site.test/page?q=1#one", TARGETS);
    shown.eval("onpopstate=function(){note('popstate')};location.hash='one';is(told(),'','hash');is(history.state,7,'kept');\
        location.href='#one';is(told(),'popstate','href');is(history.state,null,'state');is(history.length,1,'length');is(moved(),'#one one 1040 ','moved');");
    shown.tasks();
    shown.eval("is(told(),'','no hashchange');location.hash='';");
    // Without a fragment it is a request for the document.
    let mut shown = Shown::at("https://site.test/page?q=1#one", TARGETS);
    shown.eval("location.href='https://site.test/page?q=1';is(location.hash,'#one','not yet');");
    assert!(shown.page.take_navigation().unwrap().target.fragment.is_none());
}

#[test]
fn a_move_leaves_a_request_for_another_page_alone() {
    let mut shown = Shown::open(TARGETS);
    shown.eval("location.href='/next';location.hash='one';is(moved(),'#one one 1040 ','moved');");
    assert_eq!(shown.page.take_navigation().unwrap().target.display(), "https://site.test/next");
    assert_eq!(shown.page.state.fragments.take(), Some(FragmentMoved::Done));
}

#[test]
fn a_move_that_an_ended_script_left_behind_does_not_block_the_next() {
    let mut shown = Shown::open(TARGETS);
    let target = crate::navigation::resolve("#two", &shown.page.state.location.as_ref().unwrap().source).unwrap();
    shown.page.begin_job();
    Bridge { doc: &mut shown.doc, forms: &mut shown.forms, state: &mut shown.page.state }.begin_fragment_move(target, false).unwrap();
    shown.eval("is(location.hash,'#two','address');location.hash='one';is(moved(),'#one one 1040 ','moved');is(told(),'','events');");
    assert!(shown.page.state.fragments.moves.is_empty());
}

#[test]
fn a_page_without_a_layout_leaves_the_place_to_the_window() {
    let mut shown = Shown::open(TARGETS);
    shown.page.state.geometry = None;
    shown.eval("location.hash='one';is(document.querySelector(':target').id,'one','target');");
    assert_eq!(shown.page.state.fragments.take(), Some(FragmentMoved::Again));
}

#[test]
fn a_document_that_is_not_shown_any_more_goes_nowhere() {
    let mut shown = Shown::open(TARGETS);
    shown.page.state.history.document = 5;
    shown.eval("location.hash='one';is(location.hash,'','address');is(document.querySelector(':target'),null,'target');");
    assert!(shown.page.state.fragments.take().is_none() && !shown.page.has_navigation_request());
}

#[test]
fn decoded_fragment_prefers_an_id_over_an_earlier_named_anchor() {
    let mut shown = Shown::open("<a name='a b'>first</a><p></p><button id='a b'>second</button><p></p>");
    shown.eval("location.hash='a%20b';is(document.querySelector(':target'),by('a b'),'id');is(document.activeElement,by('a b'),'focus');is(history.length,2,'one move');is(told(),'','queued');");
    assert!(!shown.page.has_navigation_request());
}
