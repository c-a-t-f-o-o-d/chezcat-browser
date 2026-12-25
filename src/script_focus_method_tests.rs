//! `focus()`, `blur()` and `autofocus` in the script engine.
use super::*;

const HELP: &str = "function $(id){return document.getElementById(id)}var log=[];
    function same(value,wanted,what){if(!Object.is(value,wanted))throw (what||'value')+' '+String(value)+' is not '+String(wanted)}
    function active(){var e=document.activeElement;return e===document.body?'body':e.id}
    function told(wanted){same(log.join(' '),wanted,'events');log=[]}
    ['blur','focusout','focus','focusin','change'].forEach(function(type){document.addEventListener(type,function(e){
        if(type!=='change'&&(!(e instanceof FocusEvent)||!e.composed||e.view!==window||e.cancelable||e.bubbles!==/focus./.test(type)))throw 'flags of '+type;
        if(!e.isTrusted)throw 'trust of '+type;
        log.push(type+':'+e.target.id+(e.relatedTarget?'<>'+e.relatedTarget.id:'')+'@'+active())},true)});";

struct Fixture { doc: Document, forms: Forms, page: Page }

impl Fixture {
    fn new(body: &str) -> Self { Self::with_scripts(body, &[]) }

    fn with_scripts(body: &str, sources: &[&str]) -> Self {
        let mut doc = crate::html::parse(&format!("<!DOCTYPE html><title>t</title><style>body{{margin:0}}</style><body>{body}"));
        doc.scripting_enabled = true;
        let mut forms = Forms::new(&doc);
        let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
        page.set_geometry(crate::script_geometry::Geometry::new(640, 480, 1.0, &HashMap::new(), HashMap::new(), &crate::fonts::Book::empty()));
        let sources: Vec<_> = std::iter::once(HELP).chain(sources.iter().copied())
            .map(|source| Script { node: 0, label: "focus".into(), source: source.into() }).collect();
        let outcome = page.start(&mut doc, &mut forms, &sources);
        assert_eq!(outcome.errors, 0, "{}", page.report());
        Self { doc, forms, page }
    }

    fn run(&mut self, source: &str) {
        let errors = self.page.console_eval(&mut self.doc, &mut self.forms, source).errors;
        assert_eq!(errors, 0, "{}\n{source}", self.page.report());
    }

    fn node(&self, id: &str) -> usize { (0..self.doc.nodes.len()).find(|&node| self.doc.attr(node, "id") == Some(id)).unwrap() }

    /// Run the task that places the focus, if there is one.
    fn autofocus(&mut self) -> bool {
        let due = self.page.state.autofocus_due().is_some();
        if due { self.page.poll_timer(&mut self.doc, &mut self.forms); }
        due
    }
}

const FIELDS: &str = "<input id=a><button id=b>B</button><a id=c href=/c>C</a><div id=d tabindex=-1>D</div>";

#[test]
fn focus_moves_with_its_events_before_the_call_returns() {
    let mut page = Fixture::new(FIELDS);
    page.run("same(active(),'body');same($('a').focus(),undefined);same(active(),'a');told('focus:a@a focusin:a@a');
        $('a').focus();told('');$('c').focus();same(active(),'c');same($('c').matches(':focus'),true);same($('a').matches(':focus'),false);
        told('blur:a<>c@body focusout:a<>c@body focus:c<>a@c focusin:c<>a@c');
        $('d').focus();log=[];$('c').blur();told('');same(active(),'d');same($('d').blur(),undefined);same(active(),'body');told('blur:d@body focusout:d@body')");
}

#[test]
fn an_element_that_cannot_hold_the_focus_leaves_it_where_it_is() {
    let mut page = Fixture::new("<input id=a><p id=text>T</p><a id=name>N</a><button id=off disabled>O</button><input id=secret type=hidden>
        <div inert><button id=inert>I</button></div><button id=gone style='display:none'>G</button><button id=unseen style='visibility:hidden'>U</button>
        <div style='display:none'><a id=inside href=/x>X</a><input id=within></div><details><input id=closed style='width:0;height:0;border:0;padding:0'></details>
        <input id=tiny type=checkbox style='opacity:0;width:0;height:0;border:0;padding:0;position:absolute'><button id=late style='display:none'>L</button>
        <svg width=20 height=20><a id=shape href=/s><rect width=9 height=9 /></a><g id=stored tabindex=0 style='display:none'><rect width=9 height=9 /></g></svg>");
    page.run("$('a').focus();log=[];['text','name','off','secret','inert','gone','unseen','inside','within','closed','stored'].forEach(function(id){$(id).focus();same(active(),'a',id)});
        document.createElement('button').focus();new DOMParser().parseFromString('<button id=z>','text/html').querySelector('button').focus();same(active(),'a');told('');
        $('tiny').focus();same(active(),'tiny');$('late').style.display='block';$('late').focus();same(active(),'late');$('shape').focus();same(active(),'shape');
        $('shape').remove();same(active(),'body');log=[];$('a').focus();told('focus:a@a focusin:a@a')");
}

#[test]
fn listeners_that_move_the_focus_have_the_last_word() {
    let mut page = Fixture::new(FIELDS);
    page.run("$('a').focus();log=[];$('a').addEventListener('blur',function(){$('d').focus()},{once:true});$('b').focus();same(active(),'d');
        told('blur:a<>b@body focus:d@d focusin:d@d focusout:a<>b@d');
        $('b').addEventListener('focus',function(){$('c').focus()},{once:true});$('b').focus();same(active(),'c');
        told('blur:d<>b@body focusout:d<>b@body focus:b<>d@b blur:b<>c@body focusout:b<>c@body focus:c<>b@c focusin:c<>b@c')");
    page.run("$('c').addEventListener('blur',function(){$('a').remove()},{once:true});$('a').focus();same(active(),'body');told('blur:c<>a@body focusout:c@body');
        $('b').focus();same(active(),'b')");
}

#[test]
fn a_listener_that_fails_does_not_stop_the_move() {
    let mut page = Fixture::new(FIELDS);
    page.run("$('a').focus();$('a').addEventListener('blur',function(){log.push('broken');throw 'broken'});log=[]");
    page.page.console_eval(&mut page.doc, &mut page.forms, "$('b').focus();var after=active()");
    page.run("same(after,'b');told('blur:a<>b@body broken focusout:a<>b@body focus:b<>a@b focusin:b<>a@b')");
}

#[test]
fn options_are_read_in_order_and_control_scrolling_and_showing() {
    let mut page = Fixture::new("<input id=top><div style='height:3000px'></div><input id=low style='display:block;height:20px'><input id=end>
        <div id=panel style='height:50px;overflow:auto'><div style='height:400px'></div><button id=held style='display:block;height:20px'>H</button></div><div style='height:3000px'></div>");
    page.run("var order='';$('low').focus({get preventScroll(){order+='p';return 1},get focusVisible(){order+='f'},get other(){order+='o'}});same(order,'fp');
        same(scrollY,0);same(active(),'low');$('low').focus();var box=$('low').getBoundingClientRect();same(Math.abs(box.top+box.height/2-240)<2,true,'middle '+box.top);
        var before=scrollY;$('end').focus();same(scrollY,before,'an element in view');
        $('held').focus();var inner=$('held').getBoundingClientRect(),panel=$('panel').getBoundingClientRect();same($('panel').scrollTop>0&&inner.top>=panel.top&&inner.bottom<=panel.bottom,true,'panel');
        [1,'x',true,Symbol()].forEach(function(value){try{$('top').focus(value)}catch(error){same(error.name,'TypeError');return}throw 'accepted'});same(active(),'held');
        var mark={};try{$('top').focus({get preventScroll(){throw mark}})}catch(error){same(error,mark)}same(active(),'held');$('top').focus(null);$('top').focus(undefined);same(active(),'top')");
    assert_eq!(page.page.take_focus_shown(), None);
    page.run("$('low').focus({focusVisible:true})");
    assert_eq!(page.page.take_focus_shown(), Some(true));
    page.run("$('low').focus({focusVisible:false});$('low').focus({})");
    assert_eq!(page.page.take_focus_shown(), Some(false));
}

#[test]
fn every_kind_of_element_shares_the_members() {
    let mut page = Fixture::new("<input id=a><math id=m tabindex=0><mi>x</mi></math><svg id=s tabindex=0 width=9 height=9></svg>");
    page.run("var P=HTMLElement.prototype;['focus','blur'].forEach(function(name){var d=Object.getOwnPropertyDescriptor(P,name);
            same(d.value.name,name);same(d.value.length,0);same(d.enumerable&&d.configurable&&d.writable,true);same(Object.hasOwn(Element.prototype,name),false);same($('a')[name],P[name]);
            [$('m'),document,{}].forEach(function(other){try{P[name].call(other)}catch(error){same(error.name,'TypeError');return}throw 'accepted '+name})});
        ['m','s'].forEach(function(id){$(id).focus();same(active(),id);$(id).blur();same(active(),'body')});
        var e=$('a');same(e.autofocus,false);e.autofocus='yes';same(e.getAttribute('autofocus'),'');same(e.autofocus,true);e.autofocus=0;same(e.hasAttribute('autofocus'),false);
        same(e.inert,false);e.inert=1;same(e.getAttribute('inert'),'');same(e.inert,true);e.inert='';same(e.hasAttribute('inert'),false);same('inert' in $('m'),false);
        P.focus=function(){return 'mine'};same(e.focus(),'mine');same(document.activeElement,document.body)");
}

#[test]
fn a_refused_report_focuses_the_first_invalid_field_in_the_call() {
    let mut page = Fixture::new("<form id=f><input id=a><input id=b required><input id=c required></form>");
    page.run("$('a').focus();log=[];same($('f').checkValidity(),false);same(active(),'a');same($('f').reportValidity(),false);same(active(),'b');
        told('blur:a<>b@body focusout:a<>b@body focus:b<>a@b focusin:b<>a@b');same($('c').reportValidity(),false);same(active(),'c')");
}

#[test]
fn a_changed_text_is_told_before_its_field_loses_the_focus() {
    let mut page = Fixture::new("<input id=a value=old><input id=b>");
    let (a, b) = (page.node("a"), page.node("b"));
    let edit = |page: &mut Fixture, text: &str| {
        let control = page.forms.controls.get_mut(&a).unwrap();
        let (before, by_user) = (control.value.text(), control.last_value_change_user);
        control.value.select_all();
        control.insert(text);
        page.page.note_edit(a, before, by_user);
    };
    page.run("$('a').focus();log=[]");
    edit(&mut page, "one");
    edit(&mut page, "two");
    page.run("$('b').focus();told('change:a@a blur:a<>b@body focusout:a<>b@body focus:b<>a@b focusin:b<>a@b');$('a').focus();log=[]");
    // Back to the text that it had, and a text that a script replaced.
    edit(&mut page, "other");
    edit(&mut page, "two");
    page.run("same($('a').value,'two');$('a').blur();told('blur:a@body focusout:a@body');$('a').focus();log=[]");
    edit(&mut page, "typed");
    page.run("$('a').value='set';$('a').blur();told('blur:a@body focusout:a@body');$('a').focus();log=[]");
    edit(&mut page, "again");
    page.page.begin_job();
    assert_eq!(page.page.focus_transition(&mut page.doc, &mut page.forms, Some(a), Some(b)).errors, 0, "{}", page.page.report());
    page.run("told('change:a@a blur:a<>b@body focusout:a<>b@body focus:b<>a@b focusin:b<>a@b')");
}

#[test]
fn the_first_usable_element_with_autofocus_gets_the_focus_once() {
    let mut page = Fixture::new("<input id=off disabled autofocus><p id=text autofocus>T</p><button id=gone style='display:none' autofocus>G</button>
        <a id=link href=/l autofocus>L</a><input id=later autofocus>");
    page.run("same(active(),'body')");
    assert!(page.autofocus());
    page.run("same(active(),'link');told('focus:link@link focusin:link@link');$('link').blur();var e=document.createElement('input');e.autofocus=true;document.body.append(e)");
    assert!(!page.autofocus());
    page.run("same(active(),'body')");
}

#[test]
fn autofocus_waits_for_an_element_that_a_script_inserts() {
    for insert in ["document.body.append(box)", "document.body.insertBefore(box,document.body.firstChild)", "document.body.replaceChild(box,$('old'))",
        "document.body.innerHTML='<div><input id=new autofocus></div>'"] {
        let mut page = Fixture::new("<p id=old>Old</p>");
        assert!(!page.autofocus());
        page.run("var box=document.createElement('div'),field=document.createElement('input');field.id='new';box.append(field);document.body.append(box);box.remove()");
        assert!(!page.autofocus());
        page.run(&format!("field.autofocus=true;same(active(),'body');{insert}"));
        assert!(page.autofocus(), "{insert}");
        page.run("same(active(),'new')");
    }
}

#[test]
fn autofocus_leaves_a_focus_or_a_target_alone() {
    let mut page = Fixture::with_scripts("<input id=a autofocus><input id=b>", &["$('b').focus()"]);
    assert!(page.autofocus());
    page.run("same(active(),'b');$('b').blur()");
    assert!(!page.autofocus());
    let mut page = Fixture::new("<input id=a autofocus><p id=part>Part</p>");
    page.doc.fragment_target.set(Some(page.node("part")));
    assert!(page.autofocus());
    page.run("same(active(),'body')");
}

#[test]
fn an_endless_listener_does_not_keep_the_focus() {
    let mut page = Fixture::new(FIELDS);
    page.run("$('a').focus();$('a').addEventListener('blur',function(){for(;;);})");
    let (a, b) = (page.node("a"), page.node("b"));
    page.page.begin_job();
    page.page.state.host_work = 0;
    let outcome = page.page.focus_transition(&mut page.doc, &mut page.forms, Some(a), Some(b));
    assert!(outcome.errors > 0);
    assert_eq!(page.doc.native_focus.get(), Some(b));
    assert!(page.page.state.dom.focus.changes.is_empty());
}
