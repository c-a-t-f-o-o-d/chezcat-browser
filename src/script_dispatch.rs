//! Synchronous Event/UIEvent delivery through the current JavaScript job.
//! Author dispatch is untrusted and neither path confers input activation.
use super::*;

pub(super) struct Dispatch {
    path: Vec<u32>,
    event: usize,
    name: DomString,
    visits: Vec<(u32, bool, u8)>,
    visit: usize,
    snapshot: Vec<usize>,
    listener: usize,
    property: bool,
    pub(super) reset_form: Option<usize>,
}

impl Dispatch {
    pub(super) fn is_trusted_form_data_for(&self, target: u32, events: &[script_created_events::CreatedEvent]) -> bool {
        self.path.first() == Some(&target) && self.name == "formdata" && events[self.event].trusted
    }

    pub(super) fn storage_bytes(&self)->usize {
        self.name.capacity()+self.path.capacity()*std::mem::size_of::<u32>()
            +self.visits.capacity()*std::mem::size_of::<(u32,bool,u8)>()
            +self.snapshot.capacity()*std::mem::size_of::<usize>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn standalone_event_target_has_real_prototype_and_target_only_dispatch() {
        let(doc,_,page,outcome)=start(r#"
var t=new EventTarget({toString:function(){throw 'unused';}}),other=new EventTarget(),e=document.createEvent('Event'),log='';
if(t===other||!(t instanceof EventTarget)||Object.getPrototypeOf(t)!==EventTarget.prototype||!EventTarget.prototype.isPrototypeOf(t)||!Object.prototype.isPrototypeOf(t))throw 'ancestry';
if(t.constructor!==EventTarget||Object.prototype.toString.call(t)!=='[object EventTarget]'||Object.keys(t).length!==0)throw 'identity';
if(t.addEventListener!==other.addEventListener||t.addEventListener!==EventTarget.prototype.addEventListener||t.dispatchEvent.length!==1||t.addEventListener.length!==2)throw 'canonical methods';
var names=[];for(var key in t)names.push(key);names.sort();if(names.join(',')!=='addEventListener,dispatchEvent,removeEventListener')throw 'inherited enumeration';t.own='own';Object.defineProperty(t,'dispatchEvent',{enumerable:false,configurable:true,value:t.dispatchEvent});names=[];for(var key in t)names.push(key);names.sort();if(names.join(',')!=='addEventListener,own,removeEventListener')throw 'shadowed enumeration';delete t.dispatchEvent;delete t.own;
var d=Object.getOwnPropertyDescriptor(window,'EventTarget'),m=Object.getOwnPropertyDescriptor(EventTarget.prototype,'dispatchEvent');
if(d.enumerable||!d.writable||!d.configurable||!m.enumerable||!m.writable||!m.configurable||EventTarget.length!==0)throw 'descriptors';
var caught=0;try{EventTarget();}catch(x){if(x instanceof TypeError)caught++;}try{new t.dispatchEvent(e);}catch(x){if(x instanceof TypeError)caught++;}try{t.addEventListener.call({},'x',function(){});}catch(x){if(x instanceof TypeError)caught++;}if(caught!==3)throw 'brands';
e.initEvent('x',true,true);window.addEventListener('x',function(){throw 'window propagation';});document.addEventListener('x',function(){throw 'document propagation';});other.addEventListener('x',function(){throw 'other target';});
var mouse=document.createEvent('MouseEvent');mouse.initMouseEvent('hover',false,false,null,0,0,0,0,0,false,false,false,false,0,t);if(mouse.relatedTarget!==t)throw 'relatedTarget';
t.onclick=function(){throw 'ordinary onclick';};t.onx=function(){throw 'ordinary onx';};
t.addEventListener('x',function(ev){if(this!==t||ev!==e||ev.target!==t||ev.currentTarget!==t||ev.eventPhase!==2)throw 'target phase';log+='capture;';},{capture:true,once:true});
t.addEventListener('x',function(ev){log+='passive;';ev.preventDefault();},{passive:true});
function cancel(ev){log+='cancel;';ev.preventDefault();}t.addEventListener('x',cancel);t.addEventListener('x',cancel);
if(t.dispatchEvent(e)!==false||log!=='capture;passive;cancel;'||!e.defaultPrevented||e.currentTarget!==null||e.eventPhase!==0)throw 'dispatch';
t.removeEventListener('x',cancel);e.initEvent('x',false,true);log='';if(!t.dispatchEvent(e)||log!=='passive;'||e.defaultPrevented)throw 'once/remove/passive';
var proto=EventTarget.prototype,original=proto.dispatchEvent;proto.dispatchEvent=function(ev){return this===t&&ev===e?'prototype-override':'wrong';};if(t.dispatchEvent(e)!=='prototype-override')throw 'override';proto.dispatchEvent=original;
t.dispatchEvent=function(){return 'instance-override';};if(t.dispatchEvent(e)!=='instance-override')throw 'own override';delete t.dispatchEvent;if(t.dispatchEvent!==original)throw 'delete';
Object.defineProperty(proto,'receiverProbe',{configurable:true,get:function(){return this;}});if(t.receiverProbe!==t||other.receiverProbe!==other)throw 'getter receiver';
var saved=EventTarget;EventTarget=17;if(!(t instanceof saved)||t.constructor!==saved||window.EventTarget!==17)throw 'replaced global';delete window.EventTarget;if(typeof EventTarget!=='undefined'||Object.getPrototypeOf(t)!==proto)throw 'deleted global';
document.title='standalone-event-target-ok';
"#);
        assert_eq!(outcome.errors,0,"{}",page.report());assert_eq!(doc.title,"standalone-event-target-ok");
        assert_eq!(page.state.standalone_targets.len(),2);
    }
    #[test]
    fn standalone_event_target_capacity_failure_is_atomic_and_recovers() {
        let(mut doc,mut forms,mut page,outcome)=start("var t=new EventTarget();");assert_eq!(outcome.errors,0,"{}",page.report());
        page.state.limits.host.event_targets=1;let retained=page.state.retained;
        let out=page.console_eval(&mut doc,&mut forms,"new EventTarget();");assert_eq!(out.errors,1);assert_eq!(page.state.standalone_targets.len(),1);assert_eq!(page.state.retained,retained);
        page.state.limits.host.event_targets=crate::javascript::limits::BROWSER.host.event_targets;let out=page.console_eval(&mut doc,&mut forms,"for(var i=0;i<300;i++)new EventTarget();");assert_eq!(out.errors,0,"{}",page.report());assert_eq!(page.state.standalone_targets.len(),301);
        while page.state.standalone_targets.len()<page.state.standalone_targets.capacity(){Bridge{doc:&mut doc,forms:&mut forms,state:&mut page.state}.create_standalone_target(WINDOW).unwrap();}
        let count=page.state.standalone_targets.len();let limit=page.state.retained_limit;
        page.state.retained_limit=page.state.retained;let out=page.console_eval(&mut doc,&mut forms,"new EventTarget();");assert_eq!(out.errors,1);assert_eq!(page.state.standalone_targets.len(),count);
        page.state.retained_limit=limit;let out=page.console_eval(&mut doc,&mut forms,"var recovered=new EventTarget();if(!(recovered instanceof EventTarget))throw 'recovery';");assert_eq!(out.errors,0,"{}",page.report());
        let bridge=Bridge {doc:&mut doc,forms:&mut forms,state:&mut page.state};assert!(bridge.standalone_target_owner(0x9000_ffff).is_none());assert!(!bridge.dispatch_receiver(0x9000_ffff));assert!(!bridge.exposed_native_prototype(0x9000_ffff));
    }
    fn start(source: &str) -> (Document, Forms, Page, Outcome) {
        start_with_page(source, Page::for_test())
    }

    fn start_with_page(source: &str, mut page: Page) -> (Document, Forms, Page, Outcome) {
        let mut doc = crate::html::parse(
            "<html><body><div id=p><button id=b type=button>Click</button></div></body></html>",
        );
        doc.scripting_enabled = true;
        let mut forms = Forms::new(&doc);
        let outcome = page.start(
            &mut doc,
            &mut forms,
            &[Script {
                node: 0,
                label: "Original synchronous dispatch fixture".into(),
                source: source.into(),
            }],
        );
        (doc, forms, page, outcome)
    }

    #[test]
    fn synchronous_dispatch_reclaims_listener_temporaries_and_keeps_caller_roots() {
        let mut limits = crate::javascript::limits::BROWSER;
        limits.heap.objects = 2048;
        let (doc, _, page, outcome) = start_with_page(
            r#"
var b = document.getElementById('b'), p = document.getElementById('p');
var fixtureEvent = new Event('measure', {bubbles: true, cancelable: true});
var total = 0, order = '';
function read(item) { return item.value; }
b.addEventListener('measure', function (current) {
    if (this !== b || current !== fixtureEvent || current.isTrusted) throw 'event listener identity';
    for (var i = 0; i < 4096; i++) total += read({value: i});
    current.preventDefault();
    order += 'b';
});
p.addEventListener('measure', {
    handleEvent(current) {
        if (current !== fixtureEvent || current.currentTarget !== p) throw 'listener object';
        order += 'p';
    }
});
function verify(pending, result) {
    if (pending.value !== 42 || result !== false || total !== 4096 * 4095 / 2 ||
        order !== 'bp' || fixtureEvent.currentTarget !== null || !fixtureEvent.defaultPrevented) {
        throw 'dispatch result, caller root or event state';
    }
    document.title = 'audited dispatch complete';
}
verify({value: 42}, b.dispatchEvent(fixtureEvent));
"#,
            Page::with_limits(limits),
        );
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "audited dispatch complete");
        assert!(page.state.synthetic_dispatches.is_empty());
    }

    #[test]
    fn synchronous_dispatch_real_identity_order_cancel_and_persistent_fields() {
        let (doc, _, page, outcome) = start(
            r#"
var b=document.getElementById('b'),p=document.getElementById('p'),e=document.createEvent('Event'),log='',stamp=e.timeStamp;
e.initEvent('probe',true,true);
function record(mark,target,phase){return function(x){if(x!==e||x.target!==b||x.currentTarget!==target||this!==target||x.eventPhase!==phase||x.isTrusted)throw 'identity/phase/trust';log+=mark;};}
window.addEventListener('probe',record('w',window,1),true);document.addEventListener('probe',record('d',document,1),true);p.addEventListener('probe',record('p',p,1),true);b.addEventListener('probe',record('c',b,2),true);b.addEventListener('probe',record('t',b,2));p.addEventListener('probe',record('P',p,3));document.addEventListener('probe',record('D',document,3));window.addEventListener('probe',record('W',window,3));
b.addEventListener('probe',function(x){x.preventDefault();x.initEvent('ignored',false,false);if(x.type!=='probe'||!x.defaultPrevented)throw 'dispatch initializer';});
if(b.dispatchEvent(e)!==false||log!=='wdpctPDW'||e.target!==b||e.currentTarget!==null||e.eventPhase!==0||e.cancelBubble||e.timeStamp!==stamp||!e.defaultPrevented)throw 'completed state';
e.initEvent('next',false,false);if(e.target!==null||e.defaultPrevented||!b.dispatchEvent(e)||e.target!==b)throw 'reuse';document.title='synchronous-order-ok';
"#,
        );
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "synchronous-order-ok");
        assert!(page.state.synthetic_dispatches.is_empty());
    }
    #[test]
    fn synchronous_dispatch_snapshots_once_passive_removal_and_property_cancellation() {
        let (doc, _, page, outcome) = start(
            r#"
var b=document.getElementById('b'),e=document.createEvent('Event'),log='';e.initEvent('x',false,true);
function removed(){throw 'removed listener';}function later(){log+='C';}
b.addEventListener('x',function(x){log+='A';b.removeEventListener('x',removed);b.addEventListener('x',later);x.preventDefault();},{once:true,passive:true});b.addEventListener('x',removed);b.addEventListener('x',function(){log+='D';});
if(!b.dispatchEvent(e)||e.defaultPrevented||log!=='AD')throw 'first snapshot/passive';if(!b.dispatchEvent(e)||log!=='ADDC')throw 'once/later snapshot';
e.initEvent('click',true,true);b.onclick=function(){return false;};if(b.dispatchEvent(e)!==false||!e.defaultPrevented)throw 'on property cancellation';
document.title='snapshot-ok';
"#,
        );
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "snapshot-ok");
    }
    #[test]
    fn synchronous_dispatch_nested_invalid_reentry_detached_paths_and_stopping() {
        let (doc, _, page, outcome) = start(
            r#"
var p=document.createElement('div'),b=document.createElement('span');p.appendChild(b);var outer=document.createEvent('Event'),inner=document.createEvent('UIEvent'),log='';outer.initEvent('outer',true,true);inner.initUIEvent('inner',true,true,window,7);
document.addEventListener('outer',function(){throw 'detached reached document';});p.addEventListener('inner',function(e){if(e!==inner||e.detail!==7||e.target!==p)throw 'nested UI';log+='I';});
b.addEventListener('outer',function(e){var failed=false;try{b.dispatchEvent(e);}catch(x){failed=x.name==='InvalidStateError';}if(!failed)throw 'reentry';p.dispatchEvent(inner);if(e.target!==b||e.currentTarget!==b||e.eventPhase!==2||e.isTrusted)throw 'outer context';log+='A';e.stopPropagation();});b.addEventListener('outer',function(){log+='B';});p.addEventListener('outer',function(){throw 'stopped ancestor';});
if(!b.dispatchEvent(outer)||log!=='IAB'||outer.cancelBubble||inner.currentTarget!==null)throw 'nested/detached';
outer.initEvent('immediate',false,false);b.addEventListener('immediate',function(e){log+='X';e.stopImmediatePropagation();});b.addEventListener('immediate',function(){throw 'immediate';});b.dispatchEvent(outer);if(log!=='IABX')throw 'immediate stop';document.title='nested-ok';
"#,
        );
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "nested-ok");
    }
    #[test]
    fn synchronous_dispatch_brand_empty_mouse_boundary_borrowing_and_no_coercion() {
        let (doc, _, page, outcome) = start(
            r#"
var b=document.getElementById('b'),e=document.createEvent('Event'),mouse=document.createEvent('MouseEvent'),conversions=0,count=0,invalid=0;
for(var bad of [undefined,null,{},7,{toString:function(){conversions++;return 'x';}}]){try{b.dispatchEvent(bad);}catch(x){if(x.name==='TypeError')count++;}}
try{b.dispatchEvent();}catch(x){if(x.name==='TypeError')count++;}try{b.dispatchEvent(e);}catch(x){if(x.name==='InvalidStateError')invalid++;}
mouse.initMouseEvent('click',true,true);var fired=0;b.onclick=function(){fired++;};try{b.dispatchEvent(mouse);}catch(x){if(x.name==='NotSupportedError')invalid++;}
e.initEvent('borrowed');if(count!==6||invalid!==2||conversions||fired||e.target!==null)throw 'preflight';if(!b.dispatchEvent.call(document,e)||e.target!==document)throw 'Document borrowing';if(!document.dispatchEvent.call(window,e)||e.target!==window)throw 'Window borrowing';if(b.dispatchEvent.length!==1||b.dispatchEvent!==b.dispatchEvent)throw 'method identity';document.title='preflight-ok';
"#,
        );
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "preflight-ok");
    }
    #[test]
    fn synchronous_dispatch_exceptions_report_but_do_not_escape_and_promises_wait() {
        let (mut doc, mut forms, mut page, outcome) = start(
            r#"
var b=document.getElementById('b'),e=document.createEvent('Event'),log='';e.initEvent('x');b.addEventListener('x',function(){log+='a';Promise.resolve().then(function(){log+='p';});throw 'original listener error';});b.addEventListener('x',function(){log+='b';});
if(!b.dispatchEvent(e)||log!=='ab')throw 'listener escape/checkpoint';log+='s';document.title='caller-completed';
"#,
        );
        assert_eq!(outcome.errors, 1, "{}", page.report());
        assert_eq!(doc.title, "caller-completed");
        assert!(page.report().contains("Synthetic event listener"));
        let outcome=page.console_eval(&mut doc,&mut forms,"if(log!=='absp'||e.currentTarget!==null||e.eventPhase!==0)throw 'microtask ordering/cleanup';");
        assert_eq!(outcome.errors, 0, "{}", page.report());
    }
    #[test]
    fn synchronous_dispatch_fatal_budget_failure_cleans_up_and_valid_later_job_recovers() {
        let(mut doc,mut forms,mut page,outcome)=start("var b=document.getElementById('b'),e=document.createEvent('Event');e.initEvent('x');function heavy(){while(true){}}b.addEventListener('x',heavy);");
        assert_eq!(outcome.errors, 0, "{}", page.report());
        let outcome = page.console_eval(&mut doc, &mut forms, "b.dispatchEvent(e);");
        assert_eq!(outcome.errors, 1);
        assert!(page.state.synthetic_dispatches.is_empty());
        let event = &page.state.created_events[0];
        assert!(
            !event.dispatching && event.current.is_none() && event.phase == 0 && !event.passive
        );
        let outcome=page.console_eval(&mut doc,&mut forms,"b.removeEventListener('x',heavy);if(!b.dispatchEvent(e))throw 'recovery';document.title='dispatch-recovered';");
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "dispatch-recovered");
    }
    #[test]
    fn synchronous_dispatch_freezes_path_but_observes_listener_removal_and_addition() {
        let (doc, _, page, outcome) = start(
            r#"
var p=document.createElement('div'),b=document.createElement('span');document.body.appendChild(p);p.appendChild(b);var e=document.createEvent('Event'),log='';e.initEvent('frozen',true,false);
p.addEventListener('frozen',function(){p.removeChild(b);log+='C';b.addEventListener('frozen',function(){log+='T';},{once:true});},true);p.addEventListener('frozen',function(){log+='P';});document.addEventListener('frozen',function(){log+='D';});b.dispatchEvent(e);
if(log!=='CTPD'||b.parentNode!==null||e.target!==b)throw 'path was not frozen';document.title='frozen-path-ok';
"#,
        );
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert_eq!(doc.title, "frozen-path-ok");
    }
    #[test]
    fn synchronous_dispatch_nested_inside_native_input_preserves_trusted_cancellation() {
        let (mut doc, mut forms, mut page, outcome) = start(
            r#"
var b=document.getElementById('b'),inner=document.createEvent('Event');inner.initEvent('inside',true,true);
document.addEventListener('inside',function(e){if(e!==inner||e.isTrusted)throw 'inner trust';e.preventDefault();});
b.addEventListener('keydown',function(e){var phase=e.eventPhase,stamp=e.timeStamp;if(!e.isTrusted||b.dispatchEvent(inner)!==false||e.eventPhase!==phase||e.timeStamp!==stamp||e.target!==b||e.currentTarget!==b||e.defaultPrevented)throw 'native slot changed';e.preventDefault();document.title='native-preserved';});
"#,
        );
        assert_eq!(outcome.errors, 0, "{}", page.report());
        let node = (0..doc.nodes.len())
            .find(|&node| doc.attr(node, "id") == Some("b"))
            .unwrap();
        page.begin_job();
        let outcome = page.keyboard(
            &mut doc,
            &mut forms,
            KeyboardInput {
                down: true,
                target: Some(node),
                key: "a".into(),
                code: "KeyA".into(),
                key_code: 65,
                ..KeyboardInput::default()
            },
        );
        assert_eq!(outcome.errors, 0, "{}", page.report());
        assert!(outcome.prevented);
        assert_eq!(doc.title, "native-preserved");
    }
    #[test]
    fn synchronous_dispatch_host_budget_failure_cleans_flags_and_initializer_converts_before_noop()
    {
        let (mut doc, mut forms, mut page, outcome) = start(
            r#"
var b=document.getElementById('b'),e=document.createEvent('UIEvent'),log='';e.initUIEvent('x',true,true,window,3);b.addEventListener('x',function(event){event.initUIEvent({toString:function(){log+='T';return 'ignored';}},false,false,null,{valueOf:function(){log+='N';return 9;}});if(event.type!=='x'||event.detail!==3||event.view!==window||log!=='TN')throw 'initializer no-op conversion';});b.dispatchEvent(e);
var budgetEvent=document.createEvent('Event');budgetEvent.initEvent('budget');b.addEventListener('budget',function(event){for(var i=0;i<1000;i++){var sample=event.defaultPrevented;}});
"#,
        );
        assert_eq!(outcome.errors, 0, "{}", page.report());
        let old = page.state.limits.host_work;
        page.state.limits.host_work = 128;
        let outcome = page.console_eval(&mut doc, &mut forms, "b.dispatchEvent(budgetEvent);");
        assert_eq!(outcome.errors, 1);
        assert!(page.state.synthetic_dispatches.is_empty());
        assert!(!page.state.created_events[1].dispatching);
        assert!(
            page.state.created_events[1].target.is_some(),
            "failure must occur during listener work"
        );
        page.state.limits.host_work = old;
        let outcome = page.console_eval(
            &mut doc,
            &mut forms,
            "e.initEvent('recovery');if(!b.dispatchEvent(e))throw 'host recovery';",
        );
        assert_eq!(outcome.errors, 0, "{}", page.report());
    }
    #[test]
    fn synchronous_dispatch_nested_calls_refuse_at_runtime_guard_on_native_stack() {
        // Explicit measured production reserve for nested interpreter/host
        // callbacks. The old 1 MiB witness overflow is retained as evidence.
        std::thread::Builder::new().stack_size(8*1024*1024).spawn(|| {
            let(mut doc,mut forms,mut page,outcome)=start("var b=document.getElementById('b'),first=document.createEvent('Event');first.initEvent('recursive');function nested(){var next=document.createEvent('Event');next.initEvent('recursive');b.dispatchEvent(next);}b.addEventListener('recursive',nested);");assert_eq!(outcome.errors,0,"{}",page.report());
            let outcome=page.console_eval(&mut doc,&mut forms,"b.dispatchEvent(first);");assert_eq!(outcome.errors,1,"{}",page.report());assert!(page.report().contains("call limit")||page.report().contains("evaluation nesting"),"{}",page.report());assert!(page.state.synthetic_dispatches.is_empty());assert!(page.state.created_events.iter().all(|event|!event.dispatching&&event.current.is_none()&&event.phase==0));
            let outcome=page.console_eval(&mut doc,&mut forms,"b.removeEventListener('recursive',nested);if(!b.dispatchEvent(first))throw 'nested recovery';");assert_eq!(outcome.errors,0,"{}",page.report());
        }).unwrap().join().unwrap();
    }
    #[test]
    fn synchronous_dispatch_event_validation_scan_is_charged_before_publication() {
        let(mut doc,mut forms,mut page,outcome)=start("var b=document.getElementById('b');for(var i=0;i<32;i++){document.createEvent('Event');}var last=document.createEvent('Event');last.initEvent('small-profile');");
        assert_eq!(outcome.errors, 0, "{}", page.report());
        page.state.limits.host_work = page.state.event_lookup_work(5)-1;
        let outcome = page.console_eval(&mut doc, &mut forms, "b.dispatchEvent(last);");
        assert_eq!(outcome.errors, 1);
        assert!(page.state.synthetic_dispatches.is_empty());
        assert!(page.state.created_events[32].target.is_none());
        assert!(!page.state.created_events[32].dispatching);
    }
}

impl Bridge<'_> {
    pub(super) fn copy_event_path(&mut self,handle:u32)->Result<Vec<u32>,String> {
        let scans=self.state.event_lookup_work(1).checked_add(self.state.synthetic_dispatches.len())
            .and_then(|n|n.checked_add(1)).ok_or("Event path lookup work overflow.")?;
        self.state.work(scans)?;
        let (native,frame)=if let Some(id)=self.created_event_index(handle) {
            (false,self.state.synthetic_dispatches.iter().rposition(|frame|frame.event==id))
        } else {
            if !self.state.event.as_ref().is_some_and(|event|event.handle==handle) {return Err("Event has expired.".into());}
            (true,None)
        };
        let length=if native {self.state.event.as_ref().unwrap().path.len()}
            else {frame.map_or(0,|index|self.state.synthetic_dispatches[index].path.len())};
        self.state.work(length)?;
        let mut result=Vec::new();
        self.state.reserve_dispatch_temporary(&mut result,length,0)?;
        self.state.copies(length.saturating_mul(std::mem::size_of::<u32>()))?;
        let path=if native {self.state.event.as_ref().unwrap().path.as_slice()}
            else {frame.map(|index|self.state.synthetic_dispatches[index].path.as_slice()).unwrap_or(&[])};
        result.extend_from_slice(path);
        Ok(result)
    }
    pub(super) fn node_event_method(&self,object:u32,name:&str)->bool {
        self.namespace_receiver(object)
            && matches!(name,"addEventListener"|"removeEventListener"|"dispatchEvent")
            && !self.form_named_control(object,name)
    }
    pub(super) fn standalone_target_owner(&self,handle:u32)->Option<u32> {
        handle.checked_sub(0x9000_0000).and_then(|id|self.state.standalone_targets.get(id as usize)).copied()
            .or_else(|| self.message_port_owner(handle))
            .or_else(|| self.broadcast_owner(handle))
            .or_else(|| self.media_query_owner(handle))
            .or_else(|| self.xhr_owner(handle))
            .or_else(|| self.file_reader_owner(handle))
            .or_else(|| (handle == DOCUMENT_FONTS).then_some(WINDOW))
    }

    pub(super) fn event_target_count(&self) -> usize {
        self.state.xhr.records.len().saturating_mul(2).saturating_add(self.state.standalone_targets.len())
            .saturating_add(self.state.abort_signals.len())
            .saturating_add(self.state.message_channels.port_count())
            .saturating_add(self.state.message_channels.broadcast_count())
            .saturating_add(self.state.media_queries.len())
            .saturating_add(self.state.file_readers.len())
    }
    pub(super) fn event_target_count_refused(&self,additional:usize)->bool {
        let count=self.event_target_count();
        #[cfg(test)]
        if self.state.limits.test_entry_arenas&&additional>self.state.limits.host.event_targets.saturating_sub(count){return true;}
        count.checked_add(additional).is_none()
    }
    pub(super) fn create_standalone_target(&mut self,owner:u32)->Result<Value,String> {
        self.state.work(1)?;
        if self.event_target_count_refused(1) {
            return Err("Standalone EventTarget limit reached.".into());
        }
        let index=u32::try_from(self.state.standalone_targets.len()).map_err(|_|"EventTarget identity overflow.")?;
        let handle=0x9000_0000u32.checked_add(index).filter(|id|*id<0xc000_0000).ok_or("EventTarget identity overflow.")?;
        let available=self.state.retained_limit.saturating_sub(self.state.retained);
        let (replacement,added)=retained_storage::grow(&self.state.standalone_targets,1,available)?;
        if let Some(mut targets)=replacement {
            self.state.copies(self.state.standalone_targets.len()*std::mem::size_of::<u32>())?;
            targets.append(&mut self.state.standalone_targets);self.state.standalone_targets=targets;
        }
        self.state.standalone_targets.push(owner);
        self.state.retained+=added;
        Ok(Value::Host(handle))
    }
    pub(super) fn listener_receiver(&self,object:u32)->bool {
        self.dispatch_receiver(object)
    }

    pub(super) fn dispatch_receiver(&self, object: u32) -> bool {
        self.standalone_target_owner(object).is_some() || self.abort_signal_owner(object).is_some() || self.event_target_interface(object) || self.frame_contains_node(object).is_some() || !self.is_frame_handle(object) && self.namespace_receiver(object)
    }
    pub(super) fn validate_dispatch(
        &self,
        object: u32,
        args: &[Value],
    ) -> Result<(), (&'static str, String)> {
        if !self.dispatch_receiver(object) {
            return Err((
                "TypeError",
                "dispatchEvent requires a supported EventTarget.".into(),
            ));
        }
        let Some(Value::Host(handle)) = args.first() else {
            return Err((
                "TypeError",
                "dispatchEvent requires a genuine Event.".into(),
            ));
        };
        let Some(id) = self.created_event_index(*handle) else {
            if self
                .state
                .event
                .as_ref()
                .is_some_and(|event| event.handle == *handle)
            {
                return Err((
                    "InvalidStateError",
                    "An event already being dispatched cannot be redispatched.".into(),
                ));
            }
            if (EVENT_BASE..self.state.next_event).contains(handle) {
                return Err((
                    "NotSupportedError",
                    "Expired native input events cannot be redispatched in this subset.".into(),
                ));
            }
            return Err((
                "TypeError",
                "dispatchEvent requires a genuine Event.".into(),
            ));
        };
        let event = &self.state.created_events[id];
        if event.dispatching || !event.initialized {
            return Err((
                "InvalidStateError",
                "Event is uninitialized or already being dispatched."
                    .into(),
            ));
        }
        // A MouseEvent click requires HTML activation/rollback; other dispatched
        // mouse coordinates also need live target-relative geometry. Do not
        // fabricate either behavior. Factory/initializer support is unchanged.
        if self.mouse_receiver(*handle) {
            return Err(("NotSupportedError","MouseEvent dispatch/activation is not implemented; base Event/UIEvent dispatch is supported.".into()));
        }
        Ok(())
    }
    pub(super) fn begin_synthetic_dispatch(
        &mut self,
        object: u32,
        args: &[Value],
    ) -> Result<usize, String> {
        self.validate_dispatch(object, args)
            .map_err(|(_, message)| message)?;
        let child=self.frame_contains_node(object).map(|(owner,_)|(owner,true))
            .or_else(||self.frame_context(object).map(|_|(object,false)));
        if let Some((owner,_))=child{self.contains_child_document(owner)?;}
        self.state.rebuild(self.doc)?;
        let Value::Host(handle) = args[0] else {
            unreachable!()
        };
        let id = self.created_event_index(handle).unwrap();
        let name_len=self.state.created_events[id].name.used_bytes();
        let available=self.state.retained_limit.saturating_sub(self.state.retained);
        if name_len>available{return Err("DOM retained dispatch name allowance exhausted.".into());}
        self.state.copies(name_len)?;
        let name=self.state.created_events[id].name.try_clone()?;
        if name.capacity()>available{return Err("DOM retained dispatch name allocation exceeds allowance.".into());}
        self.state.copies(name.capacity().saturating_sub(name_len))?;
        let bubbles=self.state.created_events[id].bubbles;
        let mut path=Vec::new();self.state.push_dispatch_temporary(&mut path,object,name.capacity())?;
        if let Some((owner,node))=child {
            if node {
                let count=self.contains_child_document(owner)?.nodes.len();
                let mut current=object;let mut remaining=count;
                loop {
                    self.state.work(count.saturating_mul(2))?;
                    let parent=self.frame_get_with_caller(self.state.navigation_incumbent.or(Some(WINDOW)),current,"parentNode").ok_or("Missing native child event parent.")??;
                    let Value::Host(parent)=parent else{break;};
                    remaining=remaining.checked_sub(1).ok_or("Cyclic native child event path.")?;
                    self.state.push_dispatch_temporary(&mut path,parent,name.capacity())?;
                    current=parent;
                }
                if name!="load"{self.state.push_dispatch_temporary(&mut path,owner,name.capacity())?;}
            }
        } else if self.inert_node_type(object).is_some()&&!self.attr_receiver(object) {
            let mut parent=self.inert_observation_parent(object);
            while let Some(node)=parent {
                self.state.work(1)?;
                self.state.push_dispatch_temporary(&mut path,node,name.capacity())?;
                parent=self.inert_observation_parent(node);
            }
        } else if object==DOCUMENT {
            if name!="load"{self.state.push_dispatch_temporary(&mut path,WINDOW,name.capacity())?;}
        } else if object!=WINDOW&&self.standalone_target_owner(object).is_none()&&self.abort_signal_owner(object).is_none()&&!self.attr_receiver(object) {
            let node=node_index(object).ok_or("Event target is not a genuine DOM node.")?;
            let mut parent=self.doc.nodes.parent(node);
            while let Some(node)=parent {
                self.state.work(1)?;
                if node!=0{self.state.push_dispatch_temporary(&mut path,node_handle(node),name.capacity())?;}
                parent=self.doc.nodes.parent(node);
            }
            if self.doc.nodes.connected(node) {
                self.state.push_dispatch_temporary(&mut path,DOCUMENT,name.capacity())?;
                // Document's own load has a legacy Window target override;
                // an iframe element's load still reaches Window capture.
                if name!="load" || tag(self.doc,node)=="iframe" {
                    self.state.push_dispatch_temporary(&mut path,WINDOW,name.capacity())?;
                }
            }
        }
        let visit_count=path.len().checked_add(1).and_then(|count|count.checked_add(if bubbles{path.len()-1}else{0})).ok_or("Event phase count overflow.")?;
        self.state.work(visit_count)?;
        let mut visits=Vec::new();
        self.state.reserve_dispatch_temporary(&mut visits,visit_count,name.capacity()+path.capacity()*std::mem::size_of::<u32>())?;
        self.state.copies(visit_count.saturating_mul(std::mem::size_of::<(u32,bool,u8)>()))?;
        visits.extend(path.iter().skip(1).rev().map(|&target|(target,true,1)));
        visits.extend([(object,true,2),(object,false,2)]);
        if bubbles{visits.extend(path.iter().skip(1).map(|&target|(target,false,3)));}
        let frame=Dispatch {path,event:id,name,visits,visit:0,snapshot:Vec::new(),listener:0,property:false,reset_form:None};
        let payload=frame.storage_bytes();
        let available=self.state.retained_limit.saturating_sub(self.state.retained).checked_sub(payload).ok_or("DOM retained dispatch payload allowance exhausted.")?;
        let before=self.state.synthetic_dispatches.capacity();
        let capacity=if self.state.synthetic_dispatches.len()==before {
            let growth=before.max(4).min(available/std::mem::size_of::<Dispatch>());
            if growth==0{return Err("DOM retained dispatch frame allowance exhausted.".into());}
            before.checked_add(growth).ok_or("Dispatch frame capacity overflow.")?
        }else{before};
        let (replacement,added)=retained_storage::capacity(&self.state.synthetic_dispatches,capacity,available)?;
        self.state.work(self.state.synthetic_dispatches.len().saturating_add(1))?;
        if replacement.is_some(){self.state.copies(self.state.synthetic_dispatches.len()*std::mem::size_of::<Dispatch>())?;}
        if let Some(mut next)=replacement {next.append(&mut self.state.synthetic_dispatches);self.state.synthetic_dispatches=next;}
        let token=self.state.synthetic_dispatches.len();
        self.state.retained+=payload+added;
        self.state.synthetic_dispatches.push(frame);
        let event = &mut self.state.created_events[id];
        event.dispatching = true;
        event.trusted = false;
        event.target = Some(object);
        event.current = None;
        event.phase = 0;
        event.passive = false;
        Ok(token)
    }
    pub(super) fn next_synthetic_callback(
        &mut self,
        token: usize,
    ) -> Result<Option<crate::javascript::EventCallback>, String> {
        if token.checked_add(1) != Some(self.state.synthetic_dispatches.len()) {
            return Err("Event dispatch stack mismatch.".into());
        }
        loop {
            self.state.work(1)?;
            let (event_id,serial)={
                let frame=&mut self.state.synthetic_dispatches[token];
                let event=&mut self.state.created_events[frame.event];
                event.passive=false;
                if event.immediate {return Ok(None);}
                let serial=frame.snapshot.get(frame.listener).copied();
                if serial.is_some(){frame.listener+=1;}
                (frame.event,serial)
            };
            if let Some(serial)=serial {
                let Some((callback,target,options,property,waiting))=self.state.listeners.get(serial)
                    .map(|listener|(listener.callback.clone(),listener.target,listener.options,listener.property,listener.waiting())) else {continue;};
                if options.once {self.state.retain_listeners(|listener|listener.serial!=serial)?;}
                self.state.synthetic_dispatches[token].property=property;
                let event=&mut self.state.created_events[event_id];
                event.passive=options.passive;
                return Ok(Some(crate::javascript::EventCallback {callback,target,event:event.handle,property,waiting}));
            }
            let frame=&mut self.state.synthetic_dispatches[token];
            let event=&mut self.state.created_events[event_id];
            if event.stopped {
                return Ok(None);
            }
            let Some(&(target, capture, phase)) = frame.visits.get(frame.visit) else {
                return Ok(None);
            };
            frame.visit += 1;
            event.current = Some(target);
            event.phase = phase;
            frame.listener=0;
            if !capture && self.doc.nodes.animated() {
                let name = self.state.synthetic_dispatches[token].name.view().try_owned()?;
                self.time_by_event(target, &|wanted| name == *wanted)?;
            }
            self.state.work(self.state.listeners.len().saturating_mul(2))?;
            let frame=&self.state.synthetic_dispatches[token];
            let count=self.state.listeners.iter().filter(|listener|listener.target==target&&listener.event==frame.name&&listener.options.capture==capture).count();
            let available=self.state.retained_limit.saturating_sub(self.state.retained);
            let (replacement,added)=retained_storage::capacity(&frame.snapshot,count,available)?;
            self.state.copies(count.saturating_mul(std::mem::size_of::<usize>()))?;
            let frame=&mut self.state.synthetic_dispatches[token];
            if let Some(next)=replacement {frame.snapshot=next;}else{frame.snapshot.clear();}
            frame.snapshot.extend(self.state.listeners.iter().filter(|listener|listener.target==target&&listener.event==frame.name&&listener.options.capture==capture).map(|listener|listener.serial));
            self.state.retained+=added;
        }
    }
    pub(super) fn synthetic_callback_result(&mut self, token: usize, cancel: bool) {
        if let Some(frame) = self.state.synthetic_dispatches.get(token) {
            let event = &mut self.state.created_events[frame.event];
            if cancel && frame.property && event.cancelable && !event.passive {
                event.prevented = true;
            }
        }
    }

    pub(super) fn synthetic_window_error_handler(&self, token: usize) -> Option<u32> {
        let frame = self.state.synthetic_dispatches.get(token)?;
        let event = &self.state.created_events[frame.event];
        if frame.property && frame.name == "error" && event.current == Some(WINDOW)
            && self.error_event_receiver(event.handle)
        {
            Some(event.handle)
        } else {
            None
        }
    }

    pub(super) fn synthetic_beforeunload_handler(&self, token: usize) -> bool {
        self.state.synthetic_dispatches.get(token).is_some_and(|frame| {
            frame.property && self.legacy_beforeunload_handler(self.state.created_events[frame.event].handle)
        })
    }

    pub(super) fn synthetic_beforeunload_return(&mut self, token: usize, value: Value) -> Result<(), String> {
        let frame = self.state.synthetic_dispatches.get(token).ok_or("BeforeUnloadEvent dispatch ended.")?;
        self.apply_beforeunload_handler_return(self.state.created_events[frame.event].handle, value)
    }
    pub(super) fn synthetic_callback_error(&mut self, token: usize, message: &str) {
        if let Some(frame)=self.state.synthetic_dispatches.get(token) {
            let trusted=self.state.created_events[frame.event].trusted;
            self.state.error(if trusted {"Native event listener"}else{"Synthetic event listener"},message);
        }
    }
    pub(super) fn finish_synthetic_dispatch(&mut self, token: usize) -> bool {
        if token.checked_add(1) != Some(self.state.synthetic_dispatches.len()) {
            return false;
        }
        let frame = self.state.synthetic_dispatches.pop().unwrap();
        self.state.retained-=frame.storage_bytes();
        let event = &mut self.state.created_events[frame.event];
        event.current = None;
        event.phase = 0;
        event.dispatching = false;
        event.passive = false;
        event.stopped = false;
        event.immediate = false;
        !event.prevented
    }

    pub(super) fn finish_tracked_dispatch(&mut self, token: usize, observed: bool) -> Result<bool, String> {
        if token.checked_add(1) != Some(self.state.synthetic_dispatches.len()) {
            return Err("Tracked event dispatch stack mismatch.".into());
        }
        let event = self.state.synthetic_dispatches[token].event;
        let accepted = self.finish_synthetic_dispatch(token);
        if !observed {
            let record = &mut self.state.created_events[event];
            record.target = None;
            let handle = record.handle;
            self.rollback_base_event(handle)?;
        }
        Ok(accepted)
    }
}
