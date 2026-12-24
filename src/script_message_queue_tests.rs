//! Original shared-storage, readiness and active-payload acceptance cases.
use super::*;
fn page(source:&str)->(Document,Forms,Page) {
    let mut doc=crate::html::parse("<html><head><title>waiting</title></head><body>Messages</body></html>");doc.scripting_enabled=true;
    let mut forms=Forms::new(&doc);let mut page=Page::with_limits(crate::javascript::limits::BROWSER);
    let result=page.start(&mut doc,&mut forms,&[Script{node:0,source:source.into(),label:"Original queue fixture".into()}]);
    assert_eq!(result.errors,0,"{}",page.report());(doc,forms,page)
}
fn execute(page:&mut Page,doc:&mut Document,forms:&mut Forms,source:&str)->Value {
    page.begin_job();page.runtime.execute(source,&mut Bridge{doc,forms,state:&mut page.state}).unwrap()
}
fn post(page:&mut Page,doc:&mut Document,forms:&mut Forms,value:&Value)->Result<Value,String> {
    Bridge{doc,forms,state:&mut page.state}.message_call(PORT_BASE,POST,std::slice::from_ref(value))
}
fn poll(page:&mut Page,doc:&mut Document,forms:&mut Forms) {
    let result=page.poll_timer_at(doc,forms,Instant::now()+Duration::from_secs(1)).unwrap();
    assert_eq!(result.errors,0,"{}",page.report());
}
#[test]
fn browser_message_queue_exceeds_old_count_and_delivers_real_fifo_after_microtasks() {
    let(mut doc,mut forms,mut page)=page("var ch=new MessageChannel(),hits=0,micro=0;ch.port2.onmessage=function(e){if(e.data!==hits||micro!==hits)throw 'FIFO';hits++;Promise.resolve().then(function(){micro++;});};for(var i=0;i<5000;i++)ch.port1.postMessage(i);");
    assert_eq!(page.state.message_channels.queue.len(),5000);
    let retained=page.state.retained;
    page.state.host_work=0;page.state.copy_work=0;
    for _ in 0..5000 {assert!(page.next_timer_deadline().is_some());}
    assert_eq!(page.state.retained,retained);
    for _ in 0..5000 {poll(&mut page,&mut doc,&mut forms);}
    assert!(page.next_timer_deadline().is_none());
    assert_eq!(execute(&mut page,&mut doc,&mut forms,"if(hits!==5000||micro!==5000)throw 'lost messages';hits;").to_number(),5000.0);
    assert!(page.state.retained<=page.state.retained_limit);
}
#[test]
fn browser_message_readiness_tracks_inactive_prefix_close_and_callback_activation() {
    let(mut doc,mut forms,mut page)=page("var a=new MessageChannel(),b=new MessageChannel(),c=new MessageChannel(),trace='';a.port1.postMessage('a1');b.port1.postMessage('b1');a.port1.postMessage('a2');c.port1.postMessage('c1');b.port1.postMessage('b2');b.port2.onmessage=function(e){trace+=e.data;if(e.data==='b1'){a.port2.onmessage=function(x){trace+=x.data;};c.port2.close();}};");
    assert_eq!(page.state.message_channels.ready,Some(1));
    poll(&mut page,&mut doc,&mut forms);
    assert_eq!(page.state.message_channels.ready,Some(0));
    for _ in 0..3 {poll(&mut page,&mut doc,&mut forms);}
    assert!(page.next_timer_deadline().is_none());
    execute(&mut page,&mut doc,&mut forms,"if(trace!=='b1a1a2b2')throw trace;");
    // Closing the last queued destination releases the reusable deque backing.
    execute(&mut page,&mut doc,&mut forms,"a.port1.postMessage('cancel');a.port2.close();");
    assert_eq!(page.state.message_channels.queue.capacity(),0);
    assert_eq!(page.state.message_channels.ready,None);
}
#[test]
fn browser_message_storage_copy_and_activation_failures_are_atomic_and_recover() {
    let(mut doc,mut forms,mut page)=page("var ch=new MessageChannel();");
    let baseline=page.state.retained;let limit=page.state.retained_limit;let slot=size_of::<Message>();
    let value=Value::StringUnits(vec![0xd800,0x41]);let bytes=4;
    page.state.retained_limit=baseline+slot+bytes-1;
    assert!(post(&mut page,&mut doc,&mut forms,&value).is_err());
    assert_eq!(page.state.retained,baseline);assert_eq!(page.state.message_channels.queue.capacity(),0);
    page.state.retained_limit=baseline+slot+bytes;
    post(&mut page,&mut doc,&mut forms,&value).unwrap();
    assert_eq!(page.state.message_channels.queue.capacity(),1);assert_eq!(page.state.retained,baseline+slot+bytes);
    page.state.retained_limit=limit;
    page.state.copy_work=bytes+slot-1;
    assert!(post(&mut page,&mut doc,&mut forms,&value).unwrap_err().contains("string work limit"));
    assert_eq!(page.state.retained,baseline+slot+bytes);assert_eq!(page.state.message_channels.queue.len(),1);
    page.begin_job();post(&mut page,&mut doc,&mut forms,&value).unwrap();
    // Admission must precede both the start flag and handler publication.
    page.state.host_work=1;
    assert!(Bridge{doc:&mut doc,forms:&mut forms,state:&mut page.state}.message_call(PORT_BASE+1,SET_MESSAGE,&[Value::Null]).unwrap_err().contains("DOM work limit"));
    assert!(!page.state.message_channels.channels[0].ports[1].started);assert_eq!(page.state.message_channels.ready,None);
    page.begin_job();
    Bridge{doc:&mut doc,forms:&mut forms,state:&mut page.state}.message_call(PORT_BASE+1,START,&[]).unwrap();
    let before=(page.state.retained,page.state.message_channels.queue.len(),page.state.message_channels.ready);
    page.state.copy_work=0;
    assert!(Bridge{doc:&mut doc,forms:&mut forms,state:&mut page.state}.message_call(PORT_BASE+1,CLOSE,&[]).is_err());
    assert!(!page.state.message_channels.channels[0].ports[1].detached);
    assert_eq!((page.state.retained,page.state.message_channels.queue.len(),page.state.message_channels.ready),before);
    page.clear_message_tasks();assert_eq!(page.state.retained,baseline);assert_eq!(page.state.message_channels.ready,None);
    page.begin_job();post(&mut page,&mut doc,&mut forms,&Value::Number(7.0)).unwrap();
    assert_eq!(page.state.message_channels.ready,Some(0));
    page.clear_message_tasks();assert_eq!(page.state.retained,baseline);
}
#[test]
fn browser_message_active_payload_blocks_callback_growth_then_releases_for_recovery() {
    let(mut doc,mut forms,mut page)=page("var ch=new MessageChannel();ch.port2.onmessage=function(e){if(typeof e.data!=='string')throw 'payload';document.title=candidate;};");
    page.runtime.define_global("candidate",Value::String("t".repeat(12000))).unwrap();
    // Warm callback/native metadata with a small delivery and restore the title.
    post(&mut page,&mut doc,&mut forms,&Value::String("warm".into())).unwrap();poll(&mut page,&mut doc,&mut forms);
    execute(&mut page,&mut doc,&mut forms,"document.title='waiting';");
    post(&mut page,&mut doc,&mut forms,&Value::String("p".repeat(16000))).unwrap();
    let before=page.state.retained;let limit=page.state.retained_limit;
    // Room for the recovery and the spare node slots, but not for the payload and a title.
    page.state.retained_limit=before+16000+8500;
    let result=page.poll_timer_at(&mut doc,&mut forms,Instant::now()+Duration::from_secs(1)).unwrap();
    assert_eq!(result.errors,1,"{}",page.report());assert_eq!(doc.title,"waiting");
    assert!(page.state.message_channels.queue.is_empty());
    assert!(page.state.retained<before+16000);
    // A subsequent small payload can use the released active-message allowance.
    post(&mut page,&mut doc,&mut forms,&Value::String("recover".into())).unwrap();poll(&mut page,&mut doc,&mut forms);
    assert_eq!(doc.title.len(),12000);page.state.retained_limit=limit;
}
#[test]
fn browser_message_bigint_and_utf16_data_survive_real_delivery_and_dispatch_refusal_refunds_queue() {
    let(mut doc,mut forms,mut page)=page("var ch=new MessageChannel(),hits=0;ch.port2.onmessage=function(e){if(hits===0&&e.data!==BigInt('123456789012345678901234567890'))throw 'bigint';if(hits===1&&(e.data.length!==2||e.data.charCodeAt(0)!==55296))throw 'UTF16';hits++;};ch.port1.postMessage(BigInt('123456789012345678901234567890'));ch.port1.postMessage('\\ud800A');");
    poll(&mut page,&mut doc,&mut forms);poll(&mut page,&mut doc,&mut forms);
    assert_eq!(execute(&mut page,&mut doc,&mut forms,"hits;").to_number(),2.0);
    page.clear_message_tasks();let baseline=page.state.retained;
    post(&mut page,&mut doc,&mut forms,&Value::String("pending".into())).unwrap();
    let work=page.state.limits.host_work;page.state.limits.host_work=0;
    let result=page.poll_timer_at(&mut doc,&mut forms,Instant::now()+Duration::from_secs(1)).unwrap();
    assert_eq!(result.errors,1);assert_eq!(page.state.retained,baseline);
    assert_eq!(page.state.message_channels.queue.capacity(),0);assert_eq!(page.state.message_channels.ready,None);
    page.state.limits.host_work=work;page.begin_job();
    post(&mut page,&mut doc,&mut forms,&Value::Number(3.0)).unwrap();poll(&mut page,&mut doc,&mut forms);
    assert_eq!(execute(&mut page,&mut doc,&mut forms,"hits;").to_number(),3.0);
}


#[test]
fn browser_message_fixed_buffer_queue_refusal_and_cancellation_release_storage() {
    let (mut doc, mut forms, mut page) = page(
        "var ch=new MessageChannel(), pending=new ArrayBuffer(4096), retry=new ArrayBuffer(4096);",
    );
    let baseline = page.state.retained;
    let limit = page.state.retained_limit;
    page.state.retained_limit = baseline + 1024;
    page.begin_job();
    let failure = page.runtime.execute(
        "ch.port1.postMessage(pending,[pending]);",
        &mut Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state },
    ).unwrap_err();
    assert!(failure.contains("retained allowance"), "{failure}");
    assert_eq!(page.state.message_channels.queue.capacity(), 0);
    assert_eq!(page.state.retained, baseline);

    page.state.retained_limit = limit;
    execute(&mut page, &mut doc, &mut forms,
        "if(!pending.detached)throw 'sender reused after queue refusal';ch.port1.postMessage(retry,[retry]);");
    assert_eq!(page.state.message_channels.queue.len(), 1);
    assert!(page.state.retained >= baseline + 4096);
    assert_eq!(page.state.message_channels.ready, None);

    execute(&mut page, &mut doc, &mut forms,
        "if(!retry.detached)throw 'sender reused after queue admission';ch.port2.close();");
    assert_eq!(page.state.message_channels.queue.capacity(), 0);
    assert_eq!(page.state.retained, baseline);
}


#[test]
fn browser_message_transferred_port_retirement_releases_nested_queue_payloads() {
    let (mut doc, mut forms, mut page) = page(
        "var outer=new MessageChannel(),inner=new MessageChannel(),leaf=new MessageChannel();",
    );
    let baseline = page.state.retained;
    execute(&mut page, &mut doc, &mut forms,
        "leaf.port1.postMessage('pending');inner.port1.postMessage(0,[leaf.port2]);outer.port1.postMessage(0,[inner.port2]);");
    let channels = &page.state.message_channels;
    assert_eq!(channels.queue.len(), 3);
    assert_eq!(channels.ready, None);
    assert_eq!(channels.replacement_wrappers.len(), 2);
    let wrapper_bytes = channels.replacement_wrappers.capacity() * size_of::<ReplacementWrapper>();

    execute(&mut page, &mut doc, &mut forms, "outer.port2.close();");
    let channels = &page.state.message_channels;
    assert_eq!(channels.queue.capacity(), 0);
    assert_eq!(channels.ready, None);
    assert!(channels.port(channels.replacement_wrappers[0].endpoint).detached);
    assert!(channels.port(channels.replacement_wrappers[1].endpoint).detached);
    assert_eq!(page.state.retained, baseline + wrapper_bytes);

    execute(&mut page, &mut doc, &mut forms, "leaf.port1.postMessage('discarded');inner.port1.postMessage('discarded');");
    assert_eq!(page.state.message_channels.queue.capacity(), 0);
    assert_eq!(page.state.retained, baseline + wrapper_bytes);
}


#[test]
fn browser_message_transferred_port_refusal_retains_only_wrapper_identity() {
    let (mut doc, mut forms, mut page) = page(
        "var carrier=new MessageChannel(), pair=new MessageChannel(), pending=new ArrayBuffer(4096);",
    );
    let baseline = page.state.retained;
    let limit = page.state.retained_limit;
    page.state.retained_limit = baseline + 1024;
    page.begin_job();
    let error = page.runtime.execute(
        "carrier.port1.postMessage(pending,[pair.port2,pending]);",
        &mut Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state },
    ).unwrap_err();
    assert!(error.contains("retained allowance"), "{error}");
    let channels = &page.state.message_channels;
    assert_eq!(channels.queue.capacity(), 0);
    assert_eq!(channels.replacement_wrappers.len(), 1);
    assert!(channels.port(channels.replacement_wrappers[0].endpoint).detached);
    assert_eq!(page.state.retained, baseline + channels.replacement_wrappers.capacity() * size_of::<ReplacementWrapper>());

    page.state.retained_limit = limit;
    execute(&mut page, &mut doc, &mut forms,
        "if(!pending.detached)throw 'buffer sender was restored';pair.port1.postMessage('discarded');carrier.port1.postMessage('recovered');");
    assert_eq!(page.state.message_channels.queue.len(), 1);
}


#[test]
fn structured_clone_discards_unpublished_port_after_later_transfer_fails() {
    let (mut doc, mut forms, mut page) = page(
        "var pair=new MessageChannel(), detached=new ArrayBuffer(4);detached.transfer();",
    );
    let baseline = page.state.retained;
    execute(&mut page, &mut doc, &mut forms, "pair.port1.postMessage('pending');");
    assert_eq!(page.state.message_channels.queue.len(), 1);

    execute(&mut page, &mut doc, &mut forms, r#"
var caught=false;
try { structuredClone(pair.port2,{transfer:[pair.port2,detached]}); }
catch (error) { if(error.name!=='DataCloneError')throw error; caught=true; }
if(!caught)throw 'missing later transfer refusal';
pair.port1.postMessage('discarded');
"#);
    let channels = &page.state.message_channels;
    assert_eq!(channels.queue.capacity(), 0);
    assert_eq!(channels.replacement_wrappers.len(), 1);
    assert!(channels.port(channels.replacement_wrappers[0].endpoint).detached);
    assert_eq!(page.state.retained, baseline + channels.replacement_wrappers.capacity() * size_of::<ReplacementWrapper>());

    execute(&mut page, &mut doc, &mut forms, r#"
var recovery=new MessageChannel(), recovered=structuredClone(recovery.port2,{transfer:[recovery.port2]});
recovered.onmessage=function(e){document.title=e.data;};
recovery.port1.postMessage('synchronous clone recovered');
"#);
    poll(&mut page, &mut doc, &mut forms);
    assert_eq!(doc.title, "synchronous clone recovered");
}


#[test]
fn structured_clone_retires_unreachable_ports_and_preserves_exposed_ports() {
    let (mut doc, mut forms, mut page) = page(
        "var kept=new MessageChannel(), discarded=new MessageChannel(), unused=new MessageChannel();",
    );
    execute(&mut page, &mut doc, &mut forms, r#"
kept.port1.postMessage('kept');
discarded.port1.postMessage('unreachable');
unused.port1.postMessage('not returned');
var cloned=structuredClone(new Map([[1,kept.port2]]),{transfer:[discarded.port2,kept.port2]});
if(structuredClone(9,{transfer:[unused.port2]})!==9)throw 'primitive result';
discarded.port1.postMessage('discarded');
unused.port1.postMessage('discarded');
var receiver=cloned.get(1);
receiver.onmessage=function(e){document.title=e.data;};
"#);
    let channels = &page.state.message_channels;
    assert_eq!(channels.queue.len(), 1);
    assert_eq!(channels.ready, Some(0));
    assert_eq!(channels.replacement_wrappers.len(), 3);
    assert!(channels.port(channels.replacement_wrappers[0].endpoint).detached);
    assert!(!channels.port(channels.replacement_wrappers[1].endpoint).detached);
    assert!(channels.port(channels.replacement_wrappers[2].endpoint).detached);

    poll(&mut page, &mut doc, &mut forms);
    assert_eq!(doc.title, "kept");
    assert!(page.next_timer_deadline().is_none());
}

#[test]
fn blank_window_post_message_retirement_keeps_other_ready_tasks() {
    let (mut doc, mut forms, mut page) = page("var trace='', ch=new MessageChannel();");
    let location = crate::navigation::address(
        "https://sender.test/", &crate::navigation::Location::home(),
    ).unwrap();
    page.set_location(&location);
    execute(&mut page, &mut doc, &mut forms, r#"
var frame=document.createElement('iframe'); frame.hidden=true; document.body.appendChild(frame);
var old=frame.contentWindow;
old.addEventListener('message',function(){throw 'stale message';});
ch.port2.onmessage=function(e){trace+=e.data;};
window.onmessage=function(e){trace+=e.data;};
old.postMessage('x'.repeat(2000));
ch.port1.postMessage('port;');
postMessage('window;');
"#);
    let cancelled = page.state.message_channels.queue.front().unwrap().bytes;
    let before = page.state.retained;
    assert_eq!(page.state.message_channels.queue.len(), 3);
    execute(&mut page, &mut doc, &mut forms, "document.body.removeChild(frame);");
    assert_eq!(page.state.message_channels.queue.len(), 2);
    assert_eq!(page.state.message_channels.ready, Some(0));
    assert!(page.state.retained <= before - cancelled);
    poll(&mut page, &mut doc, &mut forms);
    poll(&mut page, &mut doc, &mut forms);
    execute(&mut page, &mut doc, &mut forms, "if(trace!=='port;window;')throw trace;");
    assert!(page.next_timer_deadline().is_none());
}

#[test]
fn child_message_channel_releases_active_and_dormant_tasks_on_removal() {
    let (mut doc, mut forms, mut page) = page("var main=new MessageChannel(), hit=0;");
    let location = crate::navigation::address(
        "https://sender.test/", &crate::navigation::Location::home(),
    ).unwrap();
    page.set_location(&location);
    execute(&mut page, &mut doc, &mut forms, r#"
var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);
var child=frame.contentWindow;
var childChannels=child.Function('return [new MessageChannel(),new MessageChannel()];')();
childChannels[0].port1.postMessage('x'.repeat(2000));
childChannels[1].port1.postMessage('y'.repeat(2000));
childChannels[1].port2.onmessage=function(){throw 'stale task';};
main.port2.onmessage=function(e){if(e.data!=='kept')throw 'wrong active task';hit++;};
main.port1.postMessage('kept');
"#);
    let before = page.state.retained;
    let queue = &page.state.message_channels.queue;
    let cancelled: usize = queue.iter().take(2).map(|task| task.bytes).sum();
    assert_eq!(queue.len(), 3);
    assert_eq!(page.state.message_channels.ready, Some(1));
    execute(&mut page, &mut doc, &mut forms, "document.body.removeChild(frame);");
    assert_eq!(page.state.message_channels.queue.len(), 1);
    assert_eq!(page.state.message_channels.ready, Some(0));
    assert!(page.state.retained <= before - cancelled);
    poll(&mut page, &mut doc, &mut forms);
    assert!(page.next_timer_deadline().is_none());
    execute(&mut page, &mut doc, &mut forms, "if(hit!==1)throw 'lost main task';");
}

#[test]
fn child_message_channel_retries_dormant_retirement_with_fresh_budget() {
    for exhaust_copy_work in [false, true] {
        let (mut doc, mut forms, mut page) = page("var main=new MessageChannel(), hit=0;");
        let location = crate::navigation::address(
            "https://sender.test/", &crate::navigation::Location::home(),
        ).unwrap();
        page.set_location(&location);
        let Value::Host(frame) = execute(&mut page, &mut doc, &mut forms, r#"
var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);
var pair=frame.contentWindow.Function('return new MessageChannel();')();
pair.port1.postMessage('x'.repeat(2000)); main.port1.postMessage('kept'); frame;
"#) else { panic!("fixture did not return its frame"); };
        let before = page.state.retained;
        let retired_bytes = page.state.message_channels.queue[0].bytes;
        assert!(retired_bytes > 0);
        assert_eq!(page.state.message_channels.queue.len(), 2);
        assert_eq!(page.state.message_channels.ready, None);
        assert!(page.next_timer_deadline().is_none());

        // Exhaust the current job at the native frame-removal commit point.
        if exhaust_copy_work {
            page.state.copy_work = 0;
        } else {
            page.state.host_work = 0;
        }
        Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state }
            .commit_blank_frames(&[node_index(frame).unwrap()], Vec::new());
        assert_eq!(page.state.message_channels.queue.len(), 2);
        assert_eq!(page.state.retained, before);
        assert!(page.next_timer_deadline().is_some());

        poll(&mut page, &mut doc, &mut forms);
        assert_eq!(page.state.message_channels.queue.len(), 1);
        assert_eq!(page.state.retained, before - retired_bytes);
        assert!(page.next_timer_deadline().is_none());
        execute(&mut page, &mut doc, &mut forms,
            "main.port2.onmessage=function(e){if(e.data!=='kept')throw 'wrong task';hit++;};");
        poll(&mut page, &mut doc, &mut forms);
        assert!(page.next_timer_deadline().is_none());
        execute(&mut page, &mut doc, &mut forms, "if(hit!==1)throw 'lost main task';");
    }
}

#[test]
fn blank_window_port_transfer_discards_unobserved_wrappers_and_pending_tasks() {
    let (mut doc, mut forms, mut page) = page("var hit=0;");
    let location = crate::navigation::address(
        "https://sender.test/", &crate::navigation::Location::home(),
    ).unwrap();
    page.set_location(&location);
    execute(&mut page, &mut doc, &mut forms, r#"
function frame(){
    var f=document.createElement('iframe');f.hidden=true;document.body.appendChild(f);return f;
}
var removed=frame(), rejected=frame(), retired=new MessageChannel(), mismatch=new MessageChannel();
var live=new MessageChannel();
live.port2.onmessage=function(e){if(e.data!=='kept')throw 'wrong message';hit++;};
retired.port1.postMessage('x'.repeat(2000));
mismatch.port1.postMessage('y'.repeat(2000));
removed.contentWindow.postMessage(retired.port2,'*',[retired.port2]);
rejected.contentWindow.postMessage(mismatch.port2,'https://other.test',[mismatch.port2]);
live.port1.postMessage('kept');
"#);
    let before = page.state.retained;
    let channels = &page.state.message_channels;
    assert_eq!(channels.queue.len(), 5);
    assert_eq!(channels.ready, Some(2));
    let removed_bytes = channels.queue[0].bytes + channels.queue[2].bytes;
    let refused_bytes = channels.queue[1].bytes + channels.queue[3].bytes;
    let removed_port = channels.replacement_wrappers[0].endpoint;
    let refused_port = channels.replacement_wrappers[1].endpoint;
    assert_ne!(channels.endpoint_owner(removed_port), WINDOW);
    assert_ne!(channels.endpoint_owner(refused_port), WINDOW);

    execute(&mut page, &mut doc, &mut forms, "document.body.removeChild(removed);");
    let channels = &page.state.message_channels;
    assert!(channels.port(removed_port).detached);
    assert!(!channels.port(refused_port).detached);
    assert_eq!(channels.queue.len(), 3);
    assert_eq!(channels.ready, Some(1));
    assert!(page.state.retained <= before - removed_bytes);
    let before_refusal = page.state.retained;

    poll(&mut page, &mut doc, &mut forms);
    let channels = &page.state.message_channels;
    assert!(channels.port(refused_port).detached);
    assert_eq!(channels.queue.len(), 1);
    assert_eq!(channels.ready, Some(0));
    assert_eq!(page.state.retained, before_refusal - refused_bytes);

    poll(&mut page, &mut doc, &mut forms);
    assert!(page.next_timer_deadline().is_none());
    execute(&mut page, &mut doc, &mut forms, "if(hit!==1)throw 'lost unrelated task';");
}
