//! Actual App acceptance of native synthetic event callbacks.
use super::*;

#[test]
fn promise_reaction_without_handler_does_not_report_to_either_window() {
    let body = r#"<!doctype html><html><body><script>
var frame=document.createElement('iframe');
frame.hidden=true;
document.body.appendChild(frame);
var child=frame.contentWindow;
var errors=0,rejections=0;
function error(e){errors++;e.preventDefault();}
function rejection(e){rejections++;e.preventDefault();}
window.addEventListener('error',error);
child.addEventListener('error',error);
window.addEventListener('unhandledrejection',rejection);
child.addEventListener('unhandledrejection',rejection);
var Species=child.Function("window.forwarded='';return function(executor){executor(function(value){window.forwarded+=value;throw value;},function(reason){window.forwarded+=reason;throw reason;});};")();
var good=Promise.resolve('resolve;'),bad=Promise.reject('reject;');
good.constructor=bad.constructor={[Symbol.species]:Species};
good.then();
bad.then(undefined,null);
queueMicrotask(function(){
    if(child.forwarded!=='resolve;reject;'||errors!==0||rejections!==0)throw 'realm-less reaction ordering or disclosure';
    setTimeout(function(){
        if(errors!==0||rejections!==0)throw 'realm-less report was deferred';
        document.title='Realm-less Promise jobs completed';
    },0);
});
</script></body></html>"#;
    assert_window_event_report(body, "Realm-less Promise jobs completed");
}

#[test]
fn designated_main_promise_reactions_report_abrupt_capabilities_in_checkpoint_order() {
    let body = r#"<!doctype html><html><body><script>
var trace='',errors=[],rejections=0,details=true;
var resolveFailure=new Error('resolve capability'),rejectFailure=new Error('reject capability');
window.addEventListener('error',function(e){
    details=details&&e instanceof ErrorEvent&&e.isTrusted&&e.cancelable&&e.target===window;
    errors.push(e.error);
    trace+='error;';
    e.preventDefault();
});
window.addEventListener('unhandledrejection',function(e){rejections++;e.preventDefault();});
function Species(executor){
    executor(function(value){trace+='resolve;';throw resolveFailure;},
             function(reason){trace+='reject;';throw rejectFailure;});
}
var fulfilled=Promise.resolve(1),rejected=Promise.reject(2);
fulfilled.constructor=rejected.constructor={[Symbol.species]:Species};
queueMicrotask(function(){trace+='first;';});
fulfilled.then(function(value){trace+='fulfilled;';return value;});
rejected.then(undefined,function(reason){trace+='rejected;';throw reason;});
if(errors.length||trace!=='')throw 'synchronous reaction report';
queueMicrotask(function(){
    if(trace!=='first;fulfilled;resolve;error;rejected;reject;error;'||!details||errors.length!==2
       ||errors[0]!==resolveFailure||errors[1]!==rejectFailure)throw 'main reaction event or ordering';
    setTimeout(function(){
        if(rejections!==0||errors.length!==2)throw 'duplicate report or synthetic rejection';
        document.title='Main Promise reaction errors reported';
    },0);
});
</script></body></html>"#;
    assert_window_event_report(body, "Main Promise reaction errors reported");
}

fn assert_window_event_report(body: &'static str, title: &str) {
    use std::time::{Duration, Instant};

    let mut app = open_loopback_event_fixture(body);
    let deadline = Instant::now() + Duration::from_secs(2);
    while app.document.title != title && Instant::now() < deadline {
        app.poll_script_timer();
        std::thread::sleep(Duration::from_millis(2));
    }
    let scripting = app.scripting.as_ref().unwrap();
    assert_eq!(scripting.error_count(), 0, "{}", scripting.report());
    assert_eq!(app.document.title, title);
}

#[test]
fn window_post_message_preserves_sender_origin_and_task_checkpoints() {
    let body = r#"<!doctype html><html><body><script>
var trace='',conversion='',messages=0,legacy='';
var senderOrigin=location.origin;
if(senderOrigin.slice(0,17)!=='http://127.0.0.1:')throw 'fixture needs a network origin';
window.onmessage=function(e){legacy+=e.data+';';};
window.addEventListener('message',function(e){
    if(!(e instanceof MessageEvent)||!e.isTrusted||e.target!==window||
       e.source!==window||e.origin!==senderOrigin||e.lastEventId!=='')throw 'wrong message metadata';
    messages++;
    trace+=e.data+';';
    queueMicrotask(function(){trace+='checkpoint;';});
    if(messages===3){
        if(trace!=='initial;one;checkpoint;two;checkpoint;three;'||legacy!=='one;two;three;')
            throw 'wrong task order';
        document.title='Main Window messages delivered';
    }
});
function refuses(operation,name){
    try{operation();}catch(error){if(error.name===name)return;throw error;}
    throw 'missing refusal '+name;
}
postMessage('one');
window.postMessage('two',{
    get targetOrigin(){conversion+='origin;';return senderOrigin+'/ignored-path';},
    get transfer(){conversion+='transfer;';return [];}
});
window.postMessage('mismatch','https://other.example');
window.postMessage('three','*',[]);
refuses(function(){postMessage('invalid','.');},'SyntaxError');
refuses(function(){postMessage(function(){},'*');},'DataCloneError');
refuses(function(){postMessage('nonempty','*',[{}]);},'DataCloneError');
var transferTrace='';
var primitiveTransfer={
    [Symbol.iterator]:function(){
        transferTrace+='open;';
        return {next:function(){return {done:false,value:7};},
                return:function(){transferTrace+='close;';return {};}};
    }
};
refuses(function(){postMessage('bad member','x'.repeat(17000),primitiveTransfer);},'TypeError');
if(transferTrace!=='open;close;')throw 'invalid transfer member did not close iterator';
refuses(function(){postMessage('oversize','x'.repeat(17000),[]);},'SyntaxError');
var frame=document.createElement('iframe');
frame.hidden=true;
document.body.appendChild(frame);
var child=frame.contentWindow;
if(typeof child.postMessage!=='function')throw 'missing child entry';
refuses(function(){child.postMessage.call({},'invalid receiver','*');},'TypeError');
if(conversion!=='transfer;origin;'||messages!==0)throw 'wrong conversion or synchronous delivery';
queueMicrotask(function(){trace='initial;';});
</script></body></html>"#;
    assert_window_event_report(body, "Main Window messages delivered");
}

/// A page file that is opened like any other page.
fn open_page_file(name: &str, body: &str) -> App {
    let path = std::env::temp_dir().join(format!("chezcat-local-page-{name}-{}.html", std::process::id()));
    std::fs::write(&path, body).unwrap();
    let mut app = App::new();
    app.set_javascript_enabled(true);
    app.open(&path);
    let _ = std::fs::remove_file(&path);
    assert!(!app.failed, "{}", app.status);
    app
}

#[test]
fn local_pages_share_an_opaque_origin_with_their_blank_frames_only() {
    let mut app = open_page_file("messages", r#"<!doctype html><html><body><script>
var frame=document.createElement('iframe'),trace='';frame.hidden=true;
document.body.appendChild(frame);
var child=frame.contentWindow;
if(window.origin!=='null'||location.origin!=='null'||child.origin!=='null'||child.location.origin!=='null')
    throw 'origin '+[window.origin,location.origin,child.origin,child.location.origin];
if(child.location.ancestorOrigins.length!==1||child.location.ancestorOrigins[0]!=='null'||
   !child.location.ancestorOrigins.contains('null'))throw 'ancestor origins';
if(frame.contentDocument===null||frame.contentDocument!==child.document||
   child.Function('return parent.document;')()!==document)throw 'access between parent and child';
if(new Request('data:text/plain,a',{referrer:'data:text/plain,b'}).referrer!=='about:client')
    throw 'a data address has an origin of its own';
var own=new BroadcastChannel('local'),inner=new child.BroadcastChannel('local');
own.onmessage=function(e){
    if(e.data!=='from child'||e.origin!=='null'||e.source!==null)throw 'channel of the parent';
    trace+='channel;';
    child.postMessage('dropped','https://example.test/');
    child.postMessage('one','/');
    child.postMessage('two','*');
};
child.addEventListener('message',function(e){
    if(e.origin!=='null'||e.source!==window||!e.isTrusted)throw 'message of the parent';
    trace+=e.data+';';
    if(e.data==='two')child.Function('parent.postMessage("reply","/");')();
});
window.onmessage=function(e){
    if(e.data!=='reply'||e.origin!=='null'||e.source!==child||trace!=='channel;one;two;')throw 'reply '+trace;
    document.title='Local page heard its frame';
};
// The address changes and the origin does not.
history.pushState(null,'','#part');if(location.hash!=='#part')throw 'address';
inner.postMessage('from child');
</script></body></html>"#);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while app.document.title != "Local page heard its frame" && std::time::Instant::now() < deadline {
        app.poll_script_timer();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let scripting = app.scripting.as_ref().unwrap();
    assert_eq!(scripting.error_count(), 0, "{}", scripting.report());
    assert_eq!(app.document.title, "Local page heard its frame");
}

#[test]
fn blank_window_post_message_uses_destination_realm_and_retires_detached_tasks() {
    let body = r#"<!doctype html><html><body><script>
function createFrame(){
    var frame=document.createElement('iframe'); frame.hidden=true;
    document.body.appendChild(frame);
    return frame;
}
var first=createFrame(), survivor=createFrame(), old=first.contentWindow;
var child=survivor.contentWindow, trace='', origin=location.origin;
var channel=new MessageChannel();
try{child.postMessage(channel.port1,'*',[document]);throw 'missing unsupported native transfer refusal';}
catch(error){if(error.name!=='DataCloneError')throw error;}
channel.port1.postMessage('still attached');
old.addEventListener('message',function(){throw 'delivered to detached document';});
old.postMessage('doomed',origin);
document.body.removeChild(first);
document.body.appendChild(first);
var replacement=first.contentWindow;
if(replacement===old)throw 'reused recipient identity';
replacement.addEventListener('message',function(){throw 'delivered stale message to replacement';});
child.Function('record', 'window.onmessage=function(e){'+
    'if(e.data.label!=="deliver"||!e.isTrusted||e.source!==parent||e.origin!==window.origin)'+
    'throw "invalid child sender or payload";'+
    'if(e.target!==window||!(e instanceof MessageEvent)||e.lastEventId!==""||e.ports.length!==0)'+
    'throw "invalid child event identity";'+
    'if(Object.getPrototypeOf(e.data)!==Object.prototype||!(e.data.nested instanceof Array)||'+
    'e.data.nested[0]!==e.data)throw "invalid child graph realm or aliases";'+
    'record("child;");parent.postMessage("reply","/");'+
    'Promise.resolve().then(function(){record("child microtask;");});'+
'};')(function(value){trace+=value;});
if(typeof child.onmessage!=='function'||child.onmessageerror!==null||
   new child.MessageEvent('constructed',{data:5}).data!==5)throw 'missing child event interface';
window.addEventListener('message',function(e){
    if(e.data!=='reply'||e.source!==child||e.origin!==origin||!e.isTrusted||
       trace!=='initial;child;child microtask;')throw 'invalid parent reply or checkpoint';
    document.title='Blank Window messages delivered';
});
child.postMessage('mismatch','https://other.example');
var graph={label:'deliver'}; graph.nested=[graph];
child.postMessage(graph,{targetOrigin:origin+'/ignored'});
graph.label='changed';
queueMicrotask(function(){trace+='initial;';});
if(trace!=='')throw 'synchronous delivery';
</script></body></html>"#;
    assert_window_event_report(body, "Blank Window messages delivered");
}

#[test]
fn blank_window_post_message_transfers_fixed_buffers_into_both_realms() {
    let body = r#"<!doctype html><html><body><script>
function makeFrame(){
    var frame=document.createElement('iframe');
    frame.hidden=true;
    document.body.appendChild(frame);
    return frame;
}
var frame=makeFrame(), child=frame.contentWindow, old=makeFrame();
var stale=old.contentWindow, trace='';
var mismatch=new ArrayBuffer(1);
child.postMessage(mismatch,'https://other.example',[mismatch]);
if(mismatch.byteLength!==0)throw 'origin mismatch kept sender backing';
var dropped=new ArrayBuffer(1);
stale.addEventListener('message',function(){throw 'delivered to retired document';});
stale.postMessage({get remove(){
    document.body.removeChild(old);
    document.body.appendChild(old);
    return dropped;
}},'*',[dropped]);
if(dropped.byteLength!==0||old.contentWindow===stale)throw 'retired transfer was not committed';
old.contentWindow.addEventListener('message',function(){throw 'delivered to replacement';});
var fixed=new ArrayBuffer(4), view=new Uint8Array(fixed);
view[1]=9;
var duplicate=new ArrayBuffer(1);
try{child.postMessage(duplicate,'*',[duplicate,duplicate]);throw 'missing duplicate refusal';}
catch(e){if(e.name!=='DataCloneError'||duplicate.byteLength!==1)throw e;}
child.Function('record','window.onmessage=function(e){'+
    'var p=e.data;if(e.source!==parent||!e.isTrusted||e.origin!==window.origin||'+
    '!(p.buffer instanceof ArrayBuffer)||!(p.view instanceof Uint8Array)||'+
    'p.view.buffer!==p.buffer||p.alias!==p.buffer||p.view[1]!==9)throw "bad child transfer";'+
    'p.view[2]=7;parent.postMessage(p.buffer,{transfer:[p.buffer]});'+
    'if(p.buffer.byteLength!==0||p.view.byteLength!==0)throw "child sender stayed attached";'+
    'Promise.resolve().then(function(){record("checkpoint");});'+
'};')(function(value){trace+=value;});
window.onmessage=function(e){
    var buffer=e.data, received=new Uint8Array(buffer);
    if(e.source!==child||!e.isTrusted||!(buffer instanceof ArrayBuffer)||
       buffer===fixed||received.length!==4||received[1]!==9||received[2]!==7||
       trace!=='checkpoint')throw 'bad parent transfer';
    document.title='Blank Window buffers transferred';
};
child.postMessage({buffer:fixed,alias:fixed,view:view},'/',[fixed]);
if(fixed.byteLength!==0||view.byteLength!==0||trace!=='')throw 'initial transfer was not synchronous';
</script></body></html>"#;
    assert_window_event_report(body, "Blank Window buffers transferred");
}

#[test]
fn window_post_message_copies_graph_snapshots_before_delivery() {
    let body = r#"<!doctype html><html><body><script>
var buffer=new ArrayBuffer(4),view=new Uint8Array(buffer),item={value:1},trace='',saved;
var payload={left:item,right:item,buffer:buffer,view:view};
payload.self=payload;
var captured=0;
Object.defineProperty(payload,'copy',{enumerable:true,get:function(){captured++;return item;}});
window.addEventListener('message',function(e){
    if(e.data==='finish'){
        if(trace!=='initial;1;micro;2;micro;'||saved.data.left.value!==1||
           saved.data.callable()!==1||captured!==4)
            throw 'mismatch, snapshot, retention or microtask order';
        document.title='Window message graphs delivered';
        return;
    }
    var graph=e.data;
    if(!e.isTrusted||e.source!==window||e.origin!==location.origin||e.data!==graph||
       graph===payload||graph.left===item||graph.left!==graph.right||graph.copy!==graph.left||
       graph.self!==graph||graph.view.buffer!==graph.buffer||graph.buffer===buffer||
       graph.view[0]!==graph.left.value||Object.getPrototypeOf(graph)!==Object.prototype)
        throw 'invalid graph delivery';
    if(!saved){
        saved=e;
        graph.callable=function(){return this.left.value;};
    }
    trace+=graph.left.value+';';
    queueMicrotask(function(){trace+='micro;';});
});
view[0]=1;
postMessage(payload);
item.value=2;view[0]=2;
postMessage(payload,'*');
item.value=3;view[0]=3;
postMessage(payload,'https://other.example');
postMessage(payload,{get targetOrigin(){return 'https://other.example/long/path?ignored=1';}});
if(captured!==4||trace!=='')throw 'not completed at enqueue';
try{postMessage({bad:function(){}},'*');throw 'missing clone refusal';}
catch(error){if(error.name!=='DataCloneError')throw error;}
postMessage('finish','*');
queueMicrotask(function(){trace='initial;';});
</script></body></html>"#;
    assert_window_event_report(body, "Window message graphs delivered");
}

#[test]
fn fixed_arraybuffer_transfer_detaches_sender_and_preserves_views() {
    let body = r#"<!doctype html><html><body><script>
function expectError(callback,name){
    try{callback();}catch(error){if(error.name===name)return;throw error;}
    throw 'missing '+name;
}
var source=new ArrayBuffer(4),bytes=new Uint8Array(source,1,2),view=new DataView(source),calls=0;
var oldIterator=bytes.values();
view.setUint8(1,17);view.setUint8(2,29);
var moved=source.transfer();
var movedBytes=new Uint8Array(moved);
if(source===moved||!source.detached||source.byteLength!==0||source.maxByteLength!==0||
    moved.detached||moved.byteLength!==4||movedBytes[1]!==17||movedBytes[2]!==29||
    bytes.buffer!==source||bytes.length!==0||bytes.byteLength!==0||bytes.byteOffset!==0||
    bytes[0]!==undefined||(0 in bytes)||Object.keys(bytes).length!==0||
    view.buffer!==source||!ArrayBuffer.isView(bytes)||!ArrayBuffer.isView(view))
    throw 'incorrect transferred storage or detached views';
expectError(function(){return view.byteLength;},'TypeError');
expectError(function(){view.getUint8(90);},'TypeError');
expectError(function(){oldIterator.next();},'TypeError');
expectError(function(){new Uint8Array(source);},'TypeError');
expectError(function(){new DataView(source, -1);},'RangeError');
expectError(function(){new Uint16Array(source, 1);},'RangeError');
expectError(function(){new Uint8Array(source, 0, -1);},'RangeError');
expectError(function(){bytes.values();},'TypeError');
expectError(function(){source.slice(0);},'TypeError');
expectError(function(){structuredClone(source);},'DataCloneError');
expectError(function(){structuredClone(bytes);},'DataCloneError');
expectError(function(){moved.transfer(-1);},'RangeError');
if(moved.detached||movedBytes[1]!==17)throw 'refused transfer detached source';
var large=moved.transferToFixedLength({valueOf:function(){calls++;return 6;}});
var grown=new Uint8Array(large);
if(calls!==1||!moved.detached||large.resizable||large.byteLength!==6||
    grown[1]!==17||grown[2]!==29||grown[4]!==0||grown[5]!==0)
    throw 'wrong transfer length or bytes';
var short=large.transferToFixedLength(2);
if(!large.detached||short.byteLength!==2||new Uint8Array(short)[1]!==17)
    throw 'shrinking transfer lost prefix';
var reentrant=new ArrayBuffer(2),nested;
expectError(function(){reentrant.transfer({valueOf:function(){nested=reentrant.transfer();return 1;}});},'TypeError');
if(!reentrant.detached||nested.byteLength!==2)throw 'reentrant transfer lost its own result';
expectError(function(){ArrayBuffer.prototype.transfer.call({}, {valueOf:function(){throw 'wrong brand touched coercion';}});},'TypeError');
var live=new Uint8Array([3,4]),seen='';
live.forEach(function(value,index){
    if(index===0){seen+=value;live.buffer.transfer();}
    else if(value===undefined){seen+=' detached';}
});
if(seen!=='3 detached')throw 'stale typed-array callback view';
function detachDuringCoercion(array,result){
    return {valueOf:function(){array.buffer.transfer();return result;}};
}
var constructorInput=new Uint8Array([6]);
expectError(function(){
    new DataView(constructorInput.buffer,detachDuringCoercion(constructorInput,9));
},'TypeError');
constructorInput=new Uint8Array([6]);
expectError(function(){
    new DataView(constructorInput.buffer,0,detachDuringCoercion(constructorInput,9));
},'RangeError');
constructorInput=new Uint8Array([6]);
expectError(function(){
    new Uint8Array(constructorInput.buffer,9,detachDuringCoercion(constructorInput,1));
},'TypeError');
var searchable=new Uint8Array([1,2]);
if(!searchable.includes(undefined,detachDuringCoercion(searchable,0)))
    throw 'includes did not observe the detached elements';
searchable=new Uint8Array([1,2]);
if(searchable.indexOf(1,detachDuringCoercion(searchable,0))!==-1)
    throw 'indexOf found a detached element';
var writable=new Uint8Array([6]);
writable.set([detachDuringCoercion(writable,9)]);
if(!writable.buffer.detached)throw 'array-like set missed detachment';
expectError(function(){writable.set([], -1);},'RangeError');
expectError(function(){writable.set([], Infinity);},'TypeError');
expectError(function(){new Uint8Array(1).set(writable);},'TypeError');
var emptySlice=new Uint8Array([6]);
if(emptySlice.slice(detachDuringCoercion(emptySlice,1)).length!==0)
    throw 'empty typed-array slice did not complete';
var replacement=new Uint8Array([6]);
expectError(function(){replacement.with(0,detachDuringCoercion(replacement,9));},'RangeError');
var decoder=new TextDecoder(),decoderInput=new Uint8Array([65]);
if(decoder.decode(decoderInput,{get stream(){decoderInput.buffer.transfer();return false;}})!==''||
    decoder.decode(decoderInput)!==''||decoder.decode(decoderInput.buffer)!=='')
    throw 'decoder did not copy detached input as empty';
var pixelSource=new Uint8ClampedArray(4);
expectError(function(){new ImageData(pixelSource,detachDuringCoercion(pixelSource,1));},'InvalidStateError');
document.title='ArrayBuffer transfer completed';
</script></body></html>"#;
    assert_window_event_report(body, "ArrayBuffer transfer completed");
}

#[test]
fn window_and_port_message_error_handlers_preserve_synthetic_event_identity() {
    let body = r#"<!doctype html><html><body><script>
var port=new MessageChannel().port1,count=0;
function receive(event){
    if(event!==synthetic||event.currentTarget!==this||event.isTrusted||
        !(event instanceof MessageEvent)||event.type!=='messageerror'||event.data!==7)
        throw 'synthetic messageerror identity';
    count++;
}
var synthetic=new MessageEvent('messageerror',{data:7});
if(!('onmessageerror' in window)||!('onmessageerror' in port)||
    window.onmessageerror!==null||port.onmessageerror!==null)
    throw 'missing native messageerror handler';
window.onmessageerror=receive;
port.onmessageerror=receive;
if(window.onmessageerror!==receive||port.onmessageerror!==receive)
    throw 'wrong messageerror handler identity';
window.dispatchEvent(synthetic);
port.dispatchEvent(synthetic);
window.onmessageerror=null;
port.onmessageerror=null;
window.dispatchEvent(synthetic);
port.dispatchEvent(synthetic);
if(count!==2||window.onmessageerror!==null||port.onmessageerror!==null)
    throw 'messageerror handler removal';
var frame=document.createElement('iframe');
frame.hidden=true;
document.body.appendChild(frame);
var child=frame.contentWindow;
var childError=new child.MessageEvent('messageerror',{data:7}), childCount=0;
function childReceive(e){
    if(e!==childError||this!==child||e.currentTarget!==child||e.isTrusted||
        !(e instanceof child.MessageEvent)||e.data!==7)throw 'child messageerror identity';
    childCount++;
}
child.Function('handler','event',
    'if(!("onmessageerror" in window)||!Object.hasOwn(window,"onmessageerror")||'+
    'Object.keys(window).indexOf("onmessage")<0||window.onmessageerror!==null)throw "missing child native slot";'+
    'window.onmessageerror=handler;'+
    'if(window.onmessageerror!==handler||parent.onmessageerror!==null)throw "handler slots were shared";'+
    'window.dispatchEvent(event);window.onmessageerror=23;window.dispatchEvent(event);'
)(childReceive,childError);
if(childCount!==1||child.onmessageerror!==null||count!==2)
    throw 'child handler removal or legacy primitive conversion';
document.title='Message error handlers delivered';
</script></body></html>"#;
    assert_window_event_report(body, "Message error handlers delivered");
}

#[test]
fn blank_window_post_message_transfers_ports_with_the_receiver_realm_and_queued_tasks() {
    let body = r#"<!doctype html><html><body><script>
var frame=document.createElement('iframe'); frame.hidden=true; document.body.appendChild(frame);
var child=frame.contentWindow, channel=new MessageChannel(), old=channel.port2;
var parentReceived=false, childReceived=false, kept=false, reply=false, nestedKept=false;
function finish(){
    if(parentReceived&&childReceived&&kept&&reply&&nestedKept)
        document.title='Blank Window ports transferred';
}
child.Function('record', 'window.onmessage=function(e){'+
    'var p=e.ports[0];'+
    'if(e.data==="move nested queue"){'+
    'if(e.ports.length!==1||!(p instanceof MessagePort))throw "wrong child carrier";'+
    'p.onmessage=function(m){'+
    'if(m.data!==m.ports[0]||!(m.data instanceof MessagePort))throw "wrong child nested port";'+
    'm.data.postMessage("nested transfer survived");};return;}'+
    'if(!e.isTrusted||e.source!==parent||e.origin!==window.origin||'+
    'e.ports.length!==1||!Object.isFrozen(e.ports)||!(e.ports instanceof Array)||'+
    'e.data.one!==p||e.data.two!==p||!(p instanceof MessagePort))throw "wrong child wrapper";'+
    'p.onmessage=function(m){'+
    'if(m.data!=="queued for child"||!(m instanceof MessageEvent))throw "wrong child queue";'+
    'p.postMessage("back through the channel");record();'+
    '};'+
    'var other=new MessageChannel(), outgoing=other.port2;'+
    'other.port1.postMessage("queued for parent");'+
    'parent.postMessage(outgoing,"/",[outgoing]);'+
    'if(!(outgoing instanceof MessagePort))throw "old wrapper lost its prototype";'+
    'outgoing.postMessage("stale child wrapper");'+
'};')(function(){childReceived=true;finish();});
channel.port1.onmessage=function(e){
    if(e.data!=='back through the channel'||reply)throw 'wrong peer response';
    reply=true;finish();
};
window.onmessage=function(e){
    var p=e.data;
    if(!e.isTrusted||e.source!==child||e.origin!==location.origin||
       e.ports[0]!==p||e.ports.length!==1||!(p instanceof MessagePort)||
       p instanceof child.MessagePort)throw 'wrong parent wrapper';
    parentReceived=true;
    p.onmessage=function(m){
        if(m.data!=='queued for parent'||kept)throw 'lost queue from retired owner';
        kept=true;finish();
    };
    document.body.removeChild(frame);
};
var carrier=new MessageChannel(), nested=new MessageChannel(), buffer=new ArrayBuffer(4);
nested.port1.onmessage=function(e){
    if(e.data!=='nested transfer survived')throw 'wrong nested message';
    nestedKept=true;finish();
};
carrier.port1.postMessage(nested.port2,[nested.port2]);
try{child.postMessage('duplicate transfer','*',[buffer,carrier.port2,carrier.port2]);throw 'missing refusal';}
catch(e){if(e.name!=='DataCloneError'||buffer.byteLength!==4)throw e;}
child.postMessage('move nested queue','*',[buffer,carrier.port2]);
if(buffer.byteLength!==0)throw 'successful mixed transfer retained sender buffer';
channel.port1.postMessage('queued for child');
child.postMessage({one:old,two:old},'/',[old]);
if(!(old instanceof MessagePort)||old instanceof child.MessagePort)throw 'old wrapper changed realm';
old.postMessage('stale main wrapper');
</script></body></html>"#;
    assert_window_event_report(body, "Blank Window ports transferred");
}

#[test]
fn child_window_structured_clone_and_message_event_preserve_receiver_ownership() {
    let body = r#"<!doctype html><html><body><script>
function frame(){
    var f=document.createElement('iframe');f.hidden=true;document.body.appendChild(f);return f;
}
function refuses(action,name){
    try{action();}catch(e){if(e.name===name)return;throw e;}
    throw 'missing refusal '+name;
}
var live=frame(), child=live.contentWindow, dead=frame(), oldWindow=dead.contentWindow;
var channel=new MessageChannel(), original=channel.port2, backing=new ArrayBuffer(8);
var view=new Uint8Array(backing,2,3);view[0]=53;
var input={p:original,alias:original,backing:backing,view:view};
input.self=input;
channel.port1.postMessage('queued before either clone');
var copy=child.structuredClone(input,{transfer:[backing,original]});
if(copy===input||copy.self!==copy||copy.p!==copy.alias||
   Object.getPrototypeOf(copy)!==child.Object.prototype||
   !(copy.p instanceof child.MessagePort)||copy.p instanceof MessagePort||
   !(copy.backing instanceof child.ArrayBuffer)||!(copy.view instanceof child.Uint8Array)||
   copy.view.buffer!==copy.backing||copy.view.byteOffset!==2||copy.view[0]!==53||
   backing.byteLength!==0||!(original instanceof MessagePort))throw 'wrong receiver clone';
original.postMessage('detached source wrapper');
var authored=new child.MessageEvent('authored',{source:copy.p,ports:[copy.p,copy.p],data:copy});
if(authored.isTrusted||authored.source!==copy.p||authored.data!==copy||
   !(authored.ports instanceof child.Array)||!Object.isFrozen(authored.ports)||
   authored.ports[0]!==copy.p||authored.ports[1]!==copy.p||authored.ports!==authored.ports)
    throw 'wrong authored child event';
var outside=new MessageEvent('outside',{source:copy.p,ports:[copy.p]});
if(outside.source!==copy.p||outside.ports[0]!==copy.p||!(outside.ports instanceof Array))
    throw 'wrong authored main event';
refuses(function(){new child.MessageEvent('forged',{ports:[Object.create(child.MessagePort.prototype)]});},'TypeError');
var local=child.Function('port','return structuredClone(port,{transfer:[port]});')(copy.p);
if(local===copy.p||!(local instanceof child.MessagePort)||authored.source!==copy.p)
    throw 'cloning a child port changed older references';
copy.p.postMessage('detached child wrapper');

var buffer=new ArrayBuffer(4), remembered=oldWindow.structuredClone;
refuses(function(){oldWindow.structuredClone({get data(){
    document.body.removeChild(dead);return null;
}},{transfer:[buffer]});},'TypeError');
if(buffer.byteLength!==4)throw 'retired recipient detached buffer';
refuses(function(){remembered(1);},'TypeError');
if(child.structuredClone({ok:true}).ok!==true)throw 'refusal affected live child';
child.Function('port',
    'port.onmessage=function(e){'+
    'if(e.data!=="queued before either clone"||!(e instanceof MessageEvent))throw "lost queued child task";'+
    'port.postMessage("reply after synchronous transfer");};'
)(local);
channel.port1.onmessage=function(e){
    if(e.data!=='reply after synchronous transfer')throw 'wrong peer callback';
    document.title='Child Window clone and event references';
};
</script></body></html>"#;
    assert_window_event_report(body, "Child Window clone and event references");
}

#[test]
fn blank_window_port_transfer_rechecks_authority_after_message_getters() {
    let body = r#"<!doctype html><html><body><script>
function frame(){
    var f=document.createElement('iframe');f.hidden=true;document.body.appendChild(f);return f;
}
function refuses(action){
    try{action();}catch(e){if(e.name==='DataCloneError')return;throw e;}
    throw 'missing transfer refusal';
}
var live=frame(), child=live.contentWindow, dead=frame(), moving=new MessageChannel();
var victim=new MessageChannel(), saved=false, moved=false, refused=false;
function finish(){
    if(saved&&moved&&refused)document.title='Port transfer authority rechecked';
}
child.Function('record','window.onmessage=function(e){'+
    'if(e.data!=="move"||e.ports.length!==1)throw "wrong transfer";'+
    'var incoming=e.ports[0], order=0;'+
    'incoming.onmessage=function(m){'+
    'if(!order++){'+
    'if(m.data.data!=="serialized"||m.ports.length!==1||!(m.ports[0] instanceof MessagePort)||'+
    '!(m.data.buffer instanceof ArrayBuffer))throw "wrong reentrant recipient realm";'+
    'm.ports[0].postMessage("transferred after reentrancy");'+
    '}else{if(m.data!=="ordinary")throw "wrong port task order";record();}'+
    '};'+
'};')(function(){moved=true;finish();});
victim.port1.onmessage=function(e){
    if(e.data!=='transferred after reentrancy')throw 'wrong victim task';
    saved=true;finish();
};
var buffer=new ArrayBuffer(4);
moving.port1.postMessage({buffer:buffer,get data(){
    child.postMessage('move','/',[moving.port2]);return 'serialized';
}},[buffer,victim.port2]);
if(buffer.byteLength!==0)throw 'buffer was not detached after receiver moved';
moving.port1.postMessage('ordinary');

var retired=dead.contentWindow.Function('return new MessageChannel();')().port2;
var otherBuffer=new ArrayBuffer(4);
refuses(function(){
    child.postMessage({get data(){
        document.body.removeChild(dead);return 'serialized';
    }},'*',[otherBuffer,retired]);
});
if(otherBuffer.byteLength!==4)throw 'detached buffer for retired source';
refused=true;finish();
</script></body></html>"#;
    assert_window_event_report(body, "Port transfer authority rechecked");
}

#[test]
fn broadcast_channel_delivers_in_creation_order_and_retires_closed_targets() {
    let body = r#"<!doctype html><html><body><script>
function frame(){
    var f=document.createElement('iframe');f.hidden=true;document.body.appendChild(f);return f;
}
function rejects(action,name){
    try{action();}catch(e){if(e.name===name)return;throw e;}
    throw 'missing '+name;
}
rejects(function(){BroadcastChannel('no new');},'TypeError');
rejects(function(){new BroadcastChannel();},'TypeError');
var name='\ud800 broadcasts', conversions=0;
var source=new BroadcastChannel({toString:function(){conversions++;return name;}});
if(source.name!==name||conversions!==1||!(source instanceof EventTarget)||source.onmessage!==null||
   source.onmessageerror!==null||BroadcastChannel.length!==1||source.postMessage.length!==1)
    throw 'incorrect broadcast interface';
var handler=function(){throw 'unexpected broadcast decode error';};
source.onmessageerror=handler;
if(source.onmessageerror!==handler)throw 'missing native messageerror handler';
source.onmessageerror=null;
if(source.onmessageerror!==null)throw 'native messageerror handler did not clear';
rejects(function(){source.postMessage();},'TypeError');
rejects(function(){source.postMessage(function(){});},'DataCloneError');
rejects(function(){BroadcastChannel.prototype.postMessage.call({},1);},'TypeError');
var split=new BroadcastChannel('\ufffd broadcasts');
source.onmessage=split.onmessage=function(){throw 'self or mismatched name received';};
var first=new BroadcastChannel(name), closing=new BroadcastChannel(name), oldFrame=frame();
var old=oldFrame.contentWindow.Function('name','return new BroadcastChannel(name);')(name);
var live=frame().contentWindow, trace='', count=0;
var child=live.Function('name','record',
    'var channel=new BroadcastChannel(name);'+
    'if(!(channel instanceof EventTarget)||channel instanceof parent.BroadcastChannel)throw "wrong child constructor";'+
    'channel.addEventListener("message",function(e){'+
    'if(location.origin!=="null"||!e.isTrusted||e.source!==null||'+
    'e.origin!==parent.location.origin||e.origin!==window.origin||e.ports.length!==0||'+
    '!(e instanceof MessageEvent)||!(e.ports instanceof Array)||e.target!==channel||'+
    'Object.getPrototypeOf(e.data)!==Object.prototype||e.data.self!==e.data||e.data.value!==7)'+
    'throw "wrong child broadcast event";'+
    'record("child;");'+
    '});return channel;'
)(name,function(value){trace+=value;});
if(!(child instanceof live.BroadcastChannel)||child instanceof BroadcastChannel)throw 'wrong child brand';
closing.onmessage=old.onmessage=function(){throw 'closed or retired target received';};
first.onmessage=function(e){
    if(!e.isTrusted||e.origin!==location.origin||e.source!==null||e.ports.length!==0||
       !(e instanceof MessageEvent)||e.target!==first||e.data.self!==e.data||e.data.value!==7)
        throw 'wrong main broadcast event';
    trace+='main;';count++;
    e.data.value=99;
    queueMicrotask(function(){trace+='micro;';});
};
setTimeout(function(){
    if(trace!=='main;micro;child;'||count!==1)throw 'delivery order or isolation '+trace;
    document.title='Broadcast channels delivered';
},30);
var data={value:7};data.self=data;
source.postMessage(data);
data.value=42;
closing.close();closing.close();
if(closing.name!==name)throw 'close changed name';
try{closing.postMessage(1);throw 'closed channel sent';}
catch(e){if(!(e instanceof DOMException)||e.name!=='InvalidStateError')throw e;}
document.body.removeChild(oldFrame);
if(trace!=='')throw 'synchronous broadcast';
</script></body></html>"#;
    assert_window_event_report(body, "Broadcast channels delivered");
}

#[test]
fn message_port_transfers_native_ports_in_both_document_realms() {
    let body = r#"<!doctype html><html><body><script>
function frame(){
    var f=document.createElement('iframe');f.hidden=true;document.body.appendChild(f);return f;
}
var f=frame(), child=f.contentWindow, retiring=frame();
var route=new MessageChannel(), local=new MessageChannel(), returned=false, queued=false, dropped=false;
function finish(){
    if(returned&&queued&&dropped)document.title='Port transfers in both document realms';
}
var other=retiring.contentWindow, dropRoute=new MessageChannel(), released=new MessageChannel();
var oldReceiver=other.structuredClone(dropRoute.port2,{transfer:[dropRoute.port2]});
oldReceiver.onmessage=function(){throw 'retired document handled a message';};
released.port1.onmessage=function(){throw 'discarded attachment remained deliverable';};
var dropBuffer=new ArrayBuffer(5);
dropRoute.port1.postMessage({buffer:dropBuffer,get retire(){
    document.body.removeChild(retiring);return true;
}},[dropBuffer,released.port2]);
if(dropBuffer.byteLength!==0)throw 'late retired message did not commit transfer';
released.port2.postMessage('stale discarded attachment');
var sendingFrame=frame(), sendingWindow=sendingFrame.contentWindow;
var senderRoute=new MessageChannel(), unused=new MessageChannel();
var childSender=sendingWindow.structuredClone(senderRoute.port2,{transfer:[senderRoute.port2]});
senderRoute.port1.onmessage=function(){throw 'message from retired sender was delivered';};
var retained=new ArrayBuffer(6), blocked=false;
try {
    childSender.postMessage({buffer:retained,get retire(){
        document.body.removeChild(sendingFrame);return true;
    }},[retained,unused.port2]);
} catch(e) {
    if(e.name!=='InvalidStateError')throw e;
    blocked=true;
}
if(!blocked||retained.byteLength!==6)throw 'retired sender mutated the transfer list';
unused.port1.onmessage=function(e){
    if(e.data!=='attachment stayed live')throw 'sender refusal lost its attachment';
    dropped=true;finish();
};
unused.port2.postMessage('attachment stayed live');

var receiver=child.structuredClone(route.port2,{transfer:[route.port2]});
var attachment=local.port2;
local.port1.postMessage('dormant attachment task');
local.port1.onmessage=function(e){
    if(e.data!=='attachment responded')throw 'wrong attachment response';
    queued=true;finish();
};
route.port1.onmessage=function(e){
    var back=e.ports[0];
    if(!e.isTrusted||e.source!==null||e.origin!==''||e.data!==back||
       e.ports.length!==1||!Object.isFrozen(e.ports)||
       !(back instanceof MessagePort)||back instanceof child.MessagePort)throw 'wrong return realm';
    back.postMessage('attachment responded');returned=true;finish();
};
child.Function('receiver',
    'receiver.onmessage=function(e){'+
    'var p=e.ports[0];'+
    'if(!e.isTrusted||e.source!==null||e.origin!==""||!(e instanceof MessageEvent)||'+
    'e.ports.length!==1||!(e.ports instanceof Array)||!Object.isFrozen(e.ports)||'+
    '!(p instanceof MessagePort)||e.data.port!==p||e.data.alias!==p||e.data.self!==e.data||'+
    '!(e.data.view instanceof Uint8Array)||e.data.view[0]!==61)throw "wrong child transfer";'+
    'p.onmessage=function(pending){'+
    'if(pending.data!=="dormant attachment task"||!(pending instanceof MessageEvent))throw "lost old task";'+
    'receiver.postMessage(p,{transfer:[p]});'+
    '};'+
    '};'
)(receiver);
var buffer=new ArrayBuffer(4), view=new Uint8Array(buffer);view[0]=61;
var data={port:attachment,alias:attachment,view:view};data.self=data;
route.port1.postMessage(data,[buffer,attachment]);
if(buffer.byteLength!==0||!(attachment instanceof MessagePort))throw 'wrong detached sender';
attachment.postMessage('stale original wrapper');
</script></body></html>"#;
    assert_window_event_report(body, "Port transfers in both document realms");
}

#[test]
fn message_port_moves_queued_attachment_graph_into_child_realm() {
    let body = r#"<!doctype html><html><body><script>
var f=document.createElement('iframe');f.hidden=true;document.body.appendChild(f);
var child=f.contentWindow, primary=new MessageChannel(), middle=new MessageChannel();
var deepest=new MessageChannel(), progress='', reply=false;
function finish(){if(reply&&progress.indexOf('fifo;')>=0)document.title='Queued port attachments followed the endpoint';}
function record(stage){progress+=stage+';';finish();}
deepest.port1.onmessage=function(e){
    if(e.data!=='child reply'||!e.isTrusted||progress.indexOf('micro;')<0)
        throw 'wrong reply or missing microtask checkpoint';
    reply=true;finish();
};
child.Function('record',
    'var outerSeen=false, micro=false;'+
    'function read(e,key){'+
    'var p=e.ports[0];'+
    'if(!e.isTrusted||!(e instanceof MessageEvent)||e.ports.length!==1||'+
    '!(e.ports instanceof Array)||!(p instanceof MessagePort)||p instanceof parent.MessagePort||'+
    'e.data[key]!==p||e.data.alias!==p)throw "wrong child attachment";'+
    'return p;}'+
    'onmessage=function initial(e){'+
    'var p=read(e,"outer");'+
    'p.onmessage=function received(item){'+
    'if(item.data==="after"){'+
    'if(!outerSeen||!micro)throw "wrong outer FIFO or microtask";record("fifo");return;}'+
    'outerSeen=true;'+
    'var q=read(item,"middle");'+
    'queueMicrotask(function(){micro=true;record("micro");});'+
    'q.onmessage=function nested(message){'+
    'if(!micro)throw "nested delivery preceded the microtask";'+
    'var inner=read(message,"deepest");inner.postMessage("child reply");};'+
    '};};'
)(record);

var oldDeep=deepest.port2, oldMiddle=middle.port2, oldPrimary=primary.port2;
middle.port1.postMessage({deepest:oldDeep,alias:oldDeep},[oldDeep]);
primary.port1.postMessage({middle:oldMiddle,alias:oldMiddle},[oldMiddle]);
primary.port1.postMessage('after');
child.postMessage({outer:oldPrimary,alias:oldPrimary},'*',[oldPrimary]);
if(!(oldPrimary instanceof MessagePort)||!(oldMiddle instanceof MessagePort)||!(oldDeep instanceof MessagePort))
    throw 'old wrappers changed realms';
oldPrimary.close();oldMiddle.close();oldDeep.postMessage('stale attachment');
if(progress!=='')throw 'synchronous queued delivery';
</script></body></html>"#;
    assert_window_event_report(body, "Queued port attachments followed the endpoint");
}

#[test]
fn child_message_channel_delivers_in_owner_realm_and_retires_detached_ports() {
    let body = r#"<!doctype html><html><body><script>
function frame(){
    var f=document.createElement('iframe'); f.hidden=true; document.body.appendChild(f);
    return f;
}
function refuses(action, name){
    try{action();}catch(e){if(e.name===name)return;throw e;}
    throw 'missing refusal '+name;
}
var live=frame(), removed=frame(), child=live.contentWindow, retiring=removed.contentWindow;
var pair=child.Function('return new MessageChannel();')(), main=new MessageChannel(), trace='';
if(!(pair instanceof child.MessageChannel)||!(pair.port1 instanceof child.MessagePort)||
   pair.port1 instanceof MessagePort||pair.port1===pair.port2||pair.port2!==pair.port2)
    throw 'incorrect native owner prototypes or identity';
refuses(function(){new child.MessagePort();}, 'TypeError');
refuses(function(){main.port1.postMessage('forged',[Object.create(child.MessagePort.prototype)]);},'DataCloneError');
var expired=retiring.Function('var c=new MessageChannel();'+
    'c.port2.onmessage=function(){throw "retired port fired";};c.port1.postMessage("old");return c;')();
document.body.removeChild(removed); document.body.appendChild(removed);
refuses(function(){expired.port1.postMessage('retired');},'InvalidStateError');
child.Function('pair','record',
    'try{pair.port1.postMessage("self",[pair.port1]);throw "missing self transfer refusal";}'+
    'catch(e){if(e.name!=="DataCloneError")throw e;}'+
    'var received=0;'+
    'pair.port2.addEventListener("message",function(e){'+
    'if(e.target!==pair.port2||!e.isTrusted||e.source!==null||e.origin!==""||'+
    '!(e instanceof MessageEvent)||e.ports.length!==0||'+
    'Object.getPrototypeOf(e.data)!==Object.prototype||!(e.data.arr instanceof Array)||'+
    'e.data.arr[0]!==e.data||e.data.step!==++received)throw "child port delivery";'+
    'record("child"+received+";");Promise.resolve().then(function(){record("micro;");});'+
    '});'+
    'pair.port2.start();'
)(pair,function(value){trace+=value;});
for(var i=1;i<=2;i++){
    var value={step:i}; value.arr=[value]; pair.port1.postMessage(value);
}
main.port2.onmessage=function(e){
    if(e.data!=='finish'||trace!=='initial;child1;micro;child2;micro;')throw 'lost port task ordering';
    document.title='Child MessageChannel delivered';
};
main.port1.postMessage('finish');
queueMicrotask(function(){trace='initial;';});
if(trace!=='')throw 'synchronous port callback';
</script></body></html>"#;
    assert_window_event_report(body, "Child MessageChannel delivered");
}

#[test]
fn message_port_copies_graphs_and_rechecks_closed_recipients() {
    let body = r#"<!doctype html><html><body><script>
var channel=new MessageChannel(),send=channel.port1,receive=channel.port2;
var closed=new MessageChannel(),item={count:1},payload={left:item,right:item};
var reads='',trace='',seenHostOptions=false;
payload.self=payload;
Object.defineProperty(payload,'count',{enumerable:true,get:function(){reads+='g';return item.count;}});
function checkError(callback,name){
    try{callback();}catch(error){if(error.name===name)return;throw error;}
    throw 'missing '+name;
}
receive.addEventListener('message',function(event){
    if(event.data==='host-options'){seenHostOptions=true;return;}
    if(event.data==='finish'){
        if(trace!=='initial;1;micro;2;micro;'||reads!=='ogggc'||!seenHostOptions)
            throw 'wrong snapshot, close or task order '+trace+' '+reads;
        document.title='MessagePort graphs delivered';
        return;
    }
    var graph=event.data;
    if(!event.isTrusted||event.target!==receive||event.origin!==''||event.source!==null||
        !Object.isFrozen(event.ports)||event.ports.length!==0||graph===payload||
        graph.left===item||graph.left!==graph.right||graph.self!==graph||graph.count!==graph.left.count)
        throw 'wrong graph or native event';
    trace+=graph.count+';';
    queueMicrotask(function(){trace+='micro;';});
});
var options={get transfer(){reads+='o';return [];}};
send.postMessage(payload,options);
item.count=2;
send.postMessage(payload,[]);
item.count=3;
checkError(function(){send.postMessage(payload,[receive,receive]);},'DataCloneError');
checkError(function(){send.postMessage(payload,42);},'TypeError');
checkError(function(){MessagePort.prototype.postMessage.call({},payload,options);},'TypeError');
checkError(function(){send.postMessage({bad:function(){}});},'DataCloneError');
closed.port2.onmessage=function(){throw 'closed recipient observed a queued message';};
closed.port1.postMessage({get value(){reads+='g';closed.port2.close();return 1;}});
closed.port1.postMessage({get value(){reads+='c';return 2;}});
checkError(function(){closed.port1.postMessage({bad:function(){}});},'DataCloneError');
if(reads!=='ogggc'||trace!=='')throw 'unexpected synchronous behavior';
receive.transfer=[];
send.postMessage('host-options',receive);
receive.start();
send.postMessage('finish');
queueMicrotask(function(){trace+='initial;';});
</script></body></html>"#;
    assert_window_event_report(body, "MessagePort graphs delivered");
}

#[test]
fn message_event_initialization_converts_owns_and_freezes_native_fields() {
    let body = r#"<!doctype html><html><body><script>
function typeError(action) {
    try { action(); } catch (error) {
        if (error instanceof TypeError) return;
        throw error;
    }
    throw 'missing TypeError';
}
var channel=new MessageChannel(), original=[channel.port1], shared={value:17}, trace='';
var defaults=new MessageEvent('message');
if(!(defaults instanceof MessageEvent)||!(defaults instanceof Event)||
   defaults.type!=='message'||defaults.isTrusted||defaults.bubbles||defaults.cancelable||
   defaults.composed||defaults.data!==null||defaults.origin!==''||
   defaults.lastEventId!==''||defaults.source!==null||!Array.isArray(defaults.ports)||
   !Object.isFrozen(defaults.ports)||defaults.ports.length!==0||defaults.ports!==defaults.ports)
    throw 'constructor defaults and brand';
var event=new MessageEvent({toString(){trace+='type;';return 'sample';}},{
    get bubbles(){trace+='bubbles;';return true;},
    get cancelable(){trace+='cancelable;';return true;},
    get composed(){trace+='composed;';return true;},
    get data(){trace+='data;';return shared;},
    get lastEventId(){trace+='id;';return {toString(){trace+='id text;';return '\ud800';}};},
    get origin(){trace+='origin;';return {toString(){trace+='origin text;';return '\ud800';}};},
    get ports(){trace+='ports;';return original;},
    get source(){trace+='source;';return window;}
});
if(trace!=='type;bubbles;cancelable;composed;data;id;id text;origin;origin text;ports;source;'||
   event.type!=='sample'||!event.bubbles||!event.cancelable||!event.composed||
   event.data!==shared||event.origin!=='\ufffd'||event.lastEventId!=='\ud800'||event.source!==window||
   event.ports===original||event.ports!==event.ports||!Object.isFrozen(event.ports)||
   event.ports[0]!==channel.port1||Object.getPrototypeOf(event.ports)!==Array.prototype||
   Object.getOwnPropertyDescriptor(event.ports,'0').writable||
   Object.getOwnPropertyDescriptor(event.ports,'0').configurable||
   Object.getOwnPropertyDescriptor(event.ports,'length').writable)
    throw 'converted fields';
typeError(function(){'use strict';event.ports[0]=channel.port2;});
typeError(function(){'use strict';event.ports.length=0;});
if(event.ports[0]!==channel.port1||event.ports.length!==1)throw 'frozen array mutation';
original[0]=channel.port2;
if(event.ports[0]!==channel.port1)throw 'list alias';
var closed=0;
var badPorts={[Symbol.iterator](){return {
    next(){return {done:false,value:Object.create(MessagePort.prototype)};},
    return(){closed++;return {};}
};}};
typeError(function(){new MessageEvent('bad',{ports:badPorts});});
typeError(function(){new MessageEvent('bad',{source:document});});
typeError(function(){new MessageEvent('bad',{ports:null});});
typeError(function(){MessageEvent('bad');});
typeError(function(){new MessageEvent();});
typeError(function(){MessageEvent.prototype.initMessageEvent.call(new Event('x'),'bad');});
if(closed!==1)throw 'invalid port iterator not closed';
var called=0, savedPorts=event.ports;
window.addEventListener('sample',function(e){
    called++;
    e.initMessageEvent('ignored',false,false,0);
    if(e.type!=='sample'||e.data!==shared||e.ports!==savedPorts)throw 'active dispatch mutation';
    e.preventDefault();
});
if(window.dispatchEvent(event)!==false||called!==1||!event.defaultPrevented)
    throw 'synthetic MessageEvent dispatch';
typeError(function(){event.initMessageEvent('bad',false,false,null,'','',document,[]);});
if(event.type!=='sample'||event.ports!==savedPorts||!event.defaultPrevented)throw 'partial legacy mutation';
event.initMessageEvent('updated',false,false,42,'legacy','id',channel.port1,[channel.port2]);
if(event.type!=='updated'||event.data!==42||event.origin!=='legacy'||event.lastEventId!=='id'||
   event.source!==channel.port1||event.ports===savedPorts||event.ports[0]!==channel.port2||
   event.defaultPrevented||event.isTrusted||event.target!==null||!event.composed)
    throw 'legacy replacement';
var legacy=document.createEvent('MessageEvent');
if(!(legacy instanceof MessageEvent)||legacy.type!==''||legacy.data!==null||!Object.isFrozen(legacy.ports))
    throw 'legacy factory';
legacy.initMessageEvent('legacy');
if(legacy.type!=='legacy'||legacy.data!==null||legacy.ports.length!==0)
    throw 'legacy defaults';
document.title='MessageEvent initialization completed';
</script></body></html>"#;
    assert_window_event_report(body, "MessageEvent initialization completed");
}

#[test]
fn window_file_reader_dispatches_native_events_and_honors_reentrant_reads() {
    let body = r#"<html><head><title>waiting</title></head><body><script>
var reader=new FileReader(), trace=[], bytes=new Uint8Array(4097), rounds=0, saved, startEvent;
bytes[0]=255; bytes[4096]=91;
var input=new File([bytes],'sample.bin');
bytes[0]=0;
function fail(error){document.title='Failed: '+error;throw error;}
if(!(reader instanceof EventTarget)||Object.getPrototypeOf(reader)!==FileReader.prototype||
   Object.getPrototypeOf(FileReader)!==EventTarget||reader.readyState!==FileReader.EMPTY||
   reader.result!==null||reader.error!==null||reader.onload!==null||
   FileReader.prototype.readAsArrayBuffer.length!==1)fail('interface');
function refuse(call,name){
    try{call();}catch(error){if(error.name===name)return;fail(error.name);}
    fail('missing '+name);
}
refuse(function(){FileReader();},'TypeError');
refuse(function(){reader.readAsArrayBuffer.call(new EventTarget(),input);},'TypeError');
refuse(function(){reader.readAsArrayBuffer(Object.create(Blob.prototype));},'TypeError');
reader.addEventListener('loadstart',function(e){
    if(this!==reader||e.target!==reader||!(e instanceof ProgressEvent)||!e.isTrusted||
       e.bubbles||e.cancelable||e.loaded!==0||reader.readyState!==reader.LOADING||reader.result!==null)
        fail('loadstart');
    startEvent=e;
    trace.push('start');
    Promise.resolve().then(function(){trace.push('start-microtask');});
});
reader.onprogress=function(e){
    if(reader.readyState!==reader.LOADING||!e.lengthComputable||e.total!==4097||e.loaded>e.total)
        fail('progress');
};
reader.onload=function(){
    if(!(reader.result instanceof ArrayBuffer)||reader.readyState!==reader.DONE||reader.error!==null||
       startEvent.currentTarget!==null||startEvent.target!==reader)
        fail('load state');
    if(++rounds===1) {
        var result=new Uint8Array(reader.result);
        if(result[0]!==255||result[4096]!==91||trace.join()!=='microtask,start,start-microtask')
            fail('first result '+trace.join());
        saved=reader.result;
        if(reader.result!==saved)fail('stable result');
        Promise.resolve().then(function(){
            reader.readAsArrayBuffer(new Blob([]));
            if(reader.result!==null)fail('result reset');
        });
    } else if(reader.result===saved||reader.result.byteLength!==0)fail('empty read');
};
reader.onloadend=function(){
    if(rounds!==2||reader.readyState!==reader.DONE)fail('obsolete loadend');
    reader.abort();
    if(reader.result!==null||reader.readyState!==reader.DONE)fail('terminal abort');
    document.title='Window FileReader delivered';
};
reader.onerror=function(){fail('read error');};
reader.readAsArrayBuffer(input);
if(trace.length||reader.readyState!==reader.LOADING)fail('scheduling');
refuse(function(){reader.readAsArrayBuffer(input);},'InvalidStateError');
Promise.resolve().then(function(){trace.push('microtask');});
</script></body></html>"#;
    assert_window_event_report(body, "Window FileReader delivered");
}

#[test]
fn structured_clone_rebuilds_error_causes_in_the_receiving_realm_and_history() {
    let body = r#"<!doctype html><html><body><script>
var detail={value:17}, error=new TypeError('message',{cause:detail});
var graph={error:error,detail:detail};
detail.error=error;
detail.graph=graph;
error.unrelated=9;
function check(copy,prototype){
    var descriptor=Object.getOwnPropertyDescriptor(copy.error,'cause');
    if(Object.getPrototypeOf(copy.error)!==prototype||copy.error.message!=='message'||
       !descriptor||descriptor.value!==copy.detail||!descriptor.writable||
       !descriptor.configurable||descriptor.enumerable||copy.detail.value!==17||
       copy.detail.error!==copy.error||copy.detail.graph!==copy||
       Object.hasOwn(copy.error,'unrelated'))throw 'wrong Error snapshot';
}
check(structuredClone(graph),TypeError.prototype);
var frame=document.createElement('iframe');
frame.hidden=true;
document.body.appendChild(frame);
var child=frame.contentWindow;
check(child.structuredClone(graph),child.TypeError.prototype);

var reads=0, accessor=new Error('accessor');
Object.defineProperty(accessor,'cause',{get:function(){reads++;throw 'cause getter';}});
if(Object.hasOwn(structuredClone(accessor),'cause')||reads!==0||
   !Object.hasOwn(structuredClone(new Error('',{cause:undefined})),'cause'))
    throw 'incorrect Error cause descriptor';

history.replaceState(graph,'');
var invalid=new Error('invalid',{cause:function(){}}), buffer=new ArrayBuffer(4);
function refuses(operation){
    try{operation();}catch(e){if(e.name==='DataCloneError')return;throw e;}
    throw 'invalid cause was accepted';
}
refuses(function(){structuredClone(invalid,{transfer:[buffer]});});
refuses(function(){history.replaceState(invalid,'');});
if(buffer.detached)throw 'serialization refusal detached sender';
check(history.state,TypeError.prototype);
document.title='Error causes survived clone and History';
</script></body></html>"#;
    assert_window_event_report(body, "Error causes survived clone and History");
}

#[test]
fn structured_clone_blob_and_file_snapshots_follow_the_receiving_graph() {
    let body = r#"<!doctype html><html><body><script>
var file=new File(['abc'],'β.txt',{type:'TEXT/PLAIN',lastModified:-73});
var blob=new Blob(['12345'],{type:'APPLICATION/OCTET-STREAM'}).slice(1,4,'CUSTOM/TYPE');
var graph={file:file,again:file,blob:blob};
graph.self=graph;
Object.defineProperty(file,'extra',{enumerable:true,get:function(){throw 'File expando was read';}});
Object.defineProperty(blob,'type',{get:function(){throw 'Blob type getter was read';}});
function check(value,realm){
    if(value===graph||value.self!==value||value.file===file||value.again!==value.file||value.blob===blob)
        throw 'snapshot graph identities';
    if(Object.getPrototypeOf(value.file)!==realm.File.prototype||!(value.file instanceof realm.Blob)||
       Object.getPrototypeOf(value.blob)!==realm.Blob.prototype||
       value.file.name!=='β.txt'||value.file.lastModified!==-73||value.file.size!==3||
       value.file.type!=='text/plain'||value.blob.type!=='custom/type'||value.blob.size!==3||
       Object.hasOwn(value.file,'extra')||Object.hasOwn(value.blob,'type'))
        throw 'snapshot metadata or realm';
}
check(structuredClone(graph),window);
history.replaceState(graph,'');
check(history.state,window);
var frame=document.createElement('iframe');
frame.hidden=true;
document.body.appendChild(frame);
var child=frame.contentWindow;
check(child.structuredClone(graph),child);
var buffer=new ArrayBuffer(8), refused=false;
try{structuredClone(graph,{transfer:[buffer,file]});}
catch(error){if(error.name!=='DataCloneError')throw error;refused=true;}
if(!refused||buffer.byteLength!==8)throw 'illegal File transfer detached buffer';
var deliveries=0, channel=new MessageChannel();
function received(){if(++deliveries===2)document.title='Blob and File clone snapshots delivered';}
child.Function('received','window.onmessage=function(event){received(event.data);};')(
    function(data){check(data,child);received();});
channel.port2.onmessage=function(event){check(event.data,window);received();};
child.postMessage(graph,location.origin);
channel.port1.postMessage(graph);
</script></body></html>"#;
    assert_window_event_report(body, "Blob and File clone snapshots delivered");
}

#[test]
fn structured_clone_error_cause_keeps_transferred_ports_reachable() {
    let body = r#"<!doctype html><html><body><script>
var frame=document.createElement('iframe');
frame.hidden=true;
document.body.appendChild(frame);
var child=frame.contentWindow;
var syncChannel=new MessageChannel(), queueChannel=new MessageChannel();
var copy=child.structuredClone(new Error('',{cause:syncChannel.port2}),{transfer:[syncChannel.port2]});
var seen=0;
function received(){if(++seen===2)document.title='Error causes carried live ports';}
if(Object.getPrototypeOf(copy.cause)!==child.MessagePort.prototype)throw 'unpublished cause port';
copy.cause.onmessage=function(e){if(e.data!=='sync')throw 'wrong sync payload';received();};
syncChannel.port1.postMessage('sync');
window.onmessage=function(e){
    if(e.data.cause!==e.ports[0]||Object.getPrototypeOf(e.data)!==Error.prototype)
        throw 'queued cause lost its port alias';
    e.data.cause.onmessage=function(message){
        if(message.data!=='queue')throw 'wrong queued payload';
        received();
    };
    queueChannel.port1.postMessage('queue');
};
window.postMessage(new Error('',{cause:queueChannel.port2}),location.origin,[queueChannel.port2]);
</script></body></html>"#;
    assert_window_event_report(body, "Error causes carried live ports");
}

#[test]
fn window_structured_clone_rebuilds_supported_graph_and_refuses_invalid_values() {
    let body = r#"<!doctype html><html><body><script>
function refuses(operation,name){
    try{operation();}catch(error){if(error.name===name)return;throw error;}
    throw 'missing refusal '+name;
}
var buffer=new ArrayBuffer(4), view=new Uint8Array(buffer), seen='';
view[0]=42;
var entry={value:5}, graph={left:entry,right:entry,view:view,buffer:buffer,array:[,entry]};
graph.self=graph;
graph.map=new Map();
graph.map.set(entry,graph);
Object.defineProperty(graph,'observable',{enumerable:true,get:function(){seen+='capture;';return entry;}});
var output=structuredClone(graph,{get transfer(){seen+='transfer;';return [];}});
if(seen!=='transfer;capture;'||output===graph||output.self!==output||output.left===entry||
   output.left!==output.right||output.observable!==output.left||output.map.get(output.left)!==output||
   0 in output.array||output.array[1]!==output.left||output.view.buffer!==output.buffer||
   output.buffer===buffer||output.view[0]!==42)throw 'graph identity or option order';
output.view[0]=7;
if(view[0]!==42||structuredClone(undefined)!==undefined||!Object.is(structuredClone(-0),-0))
    throw 'primitive or backing not copied';
if(window.structuredClone!==structuredClone||structuredClone.length!==1)
    throw 'Window operation identity';
var frame=document.createElement('iframe');
frame.hidden=true;
document.body.appendChild(frame);
var child=frame.contentWindow;
var foreign=child.Function('return {value:37};')();
var local=structuredClone(foreign);
if(Object.getPrototypeOf(local)!==Object.prototype||local.value!==37)throw 'wrong destination realm';
refuses(function(){structuredClone();},'TypeError');
refuses(function(){structuredClone(4,false);},'TypeError');
refuses(function(){structuredClone.call({},4);},'TypeError');
refuses(function(){structuredClone({uncloneable:function(){}});},'DataCloneError');
refuses(function(){structuredClone(document.body);},'DataCloneError');
refuses(function(){structuredClone(buffer,{transfer:[{}]});},'DataCloneError');
if(buffer.byteLength!==4||structuredClone({value:11}).value!==11)throw 'refusal damaged later clone';
document.title='Window structured clone completed';
</script></body></html>"#;
    assert_window_event_report(body, "Window structured clone completed");
}

#[test]
fn window_structured_clone_transfers_fixed_buffers_in_order() {
    let body = r#"<!doctype html><html><body><script>
function refuses(operation,name){
    try{operation();}catch(error){if(error.name===name)return;throw error;}
    throw 'missing refusal '+name;
}
var backing=new ArrayBuffer(8),view=new Uint8Array(backing,2,2),data=new DataView(backing,2,2);
var graph={backing:backing,view:view,data:data},order='';
Object.defineProperty(graph,'modify',{enumerable:true,get:function(){
    order+='serialize;';
    view[0]=13;
    data.setUint8(1,17);
    return view;
}});
var copy=structuredClone(graph,{get transfer(){order+='options;';return [backing];}});
if(order!=='options;serialize;'||!backing.detached||view.length!==0||
    copy.backing===backing||copy.backing.byteLength!==8||copy.view!==copy.modify||
    copy.view.buffer!==copy.backing||copy.data.buffer!==copy.backing||
    copy.view.byteOffset!==2||copy.data.byteOffset!==2||
    copy.view[0]!==13||copy.data.getUint8(1)!==17)throw 'transfer graph identity or bytes';
var duplicated=new ArrayBuffer(2);
refuses(function(){structuredClone(duplicated,{transfer:[duplicated,duplicated]});},'DataCloneError');
refuses(function(){structuredClone(duplicated,{transfer:[duplicated,{}]});},'DataCloneError');
refuses(function(){structuredClone(duplicated,{transfer:[duplicated,1]});},'TypeError');
refuses(function(){structuredClone({bad:function(){}},{transfer:[duplicated]});},'DataCloneError');
if(duplicated.detached)throw 'pre-transfer failure detached sender';
var a=new ArrayBuffer(4),b=new ArrayBuffer(4),c=new ArrayBuffer(4);
b.transfer();
var observed=false;
var value={get observe(){observed=true;return a;}};
refuses(function(){structuredClone(value,{transfer:[a,b,c]});},'DataCloneError');
if(!observed||!a.detached||c.detached)throw 'commit did not stop at the detached entry';
var first=new ArrayBuffer(4),second=new ArrayBuffer(4),nested;
var options={get detach(){nested=second.transfer();return 7;}};
refuses(function(){structuredClone(options,{transfer:[first,second]});},'DataCloneError');
if(!first.detached||nested.byteLength!==4||!second.detached)throw 'reentrant commit order';
var unused=new ArrayBuffer(0);
if(!Object.is(structuredClone(-0,{transfer:[unused]}),-0)||!unused.detached)
    throw 'unreferenced transfer did not detach';
var valid=new ArrayBuffer(2),advanced=0,closed=0;
var sequence={};
sequence[Symbol.iterator]=function(){
    return {next:function(){
        advanced++;
        return advanced===1?{done:false,value:valid}:{done:false,value:3};
    },return:function(){closed++;return {done:true};}};
};
refuses(function(){structuredClone(valid,{transfer:sequence});},'TypeError');
if(closed!==1||advanced!==2||valid.detached)throw 'conversion did not close the sequence';
var original=new Uint8Array([23]);
var restored=structuredClone(original,{transfer:[original.buffer]});
if(restored[0]!==23||!original.buffer.detached)throw 'failed clone damaged later transfer';
var direct=structuredClone(restored);
if(!(direct instanceof Uint8Array)||direct.buffer===restored.buffer||direct[0]!==23)
    throw 'direct view clone used its backing as the root';
document.title='Window fixed buffer transfer completed';
</script></body></html>"#;
    assert_window_event_report(body, "Window fixed buffer transfer completed");
}

#[test]
fn legacy_event_handler_skips_detached_child_realm_during_native_and_nested_dispatch() {
    let body = r#"<!doctype html><html><head><title>Legacy handler fixture</title></head><body>
<button id=run type=button>Detach legacy handler</button><script>
var frame=document.createElement('iframe');
frame.hidden=true;
document.body.appendChild(frame);
var child=frame.contentWindow,button=document.getElementById('run'),hits=0,events=0;
function mark(){hits++;return false;}
var legacy=child.Function('mark','return function(e){return mark();};')(mark);
button.onclick=legacy.bind(null);
if(button.dispatchEvent(new Event('click',{cancelable:true}))!==false||hits!==1)throw 'live child handler';
button.addEventListener('click',function(e){
    if(e.isTrusted)document.body.removeChild(frame);
},{capture:true});
button.addEventListener('click',function(e){
    events++;
    if(!e.isTrusted)return;
    if(e.defaultPrevented||hits!==1||!child.closed)throw 'native handler crossed detachment';
    if(!button.dispatchEvent(new Event('click',{cancelable:true}))||hits!==1||events!==2)
        throw 'nested legacy handler crossed detachment';
    if(legacy()!==false||hits!==2)throw 'retained ordinary call lost identity';
    document.title='Detached legacy handler refused';
});
</script></body></html>"#;
    let mut app = open_loopback_event_fixture(body);
    let run = (0..app.document.nodes.len())
        .find(|&node| app.document.attr(node, "id") == Some("run"))
        .unwrap();
    let control = app.page.controls.iter().find(|control| control.node == run).unwrap();
    let x = control.x + 12;
    let y = app.content_top() + control.y + 12 - app.scroll;
    app.pointer_down(x, y, false);
    app.pointer_up(x, y);
    let scripting = app.scripting.as_ref().unwrap();
    assert_eq!(scripting.error_count(), 0, "{}", scripting.report());
    assert_eq!(app.document.title, "Detached legacy handler refused");
}

fn open_loopback_event_fixture(body: &'static str) -> App {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::time::{Duration, Instant};

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut stream = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    assert!(Instant::now() < deadline, "Loopback request timeout");
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(error) => panic!("Loopback listener failed: {error}"),
            }
        };
        stream.set_nonblocking(false).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        stream.set_write_timeout(Some(Duration::from_secs(3))).unwrap();
        let mut request = [0; 8192];
        assert_ne!(stream.read(&mut request).unwrap(), 0);
        write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
    });
    let mut app = App::new();
    app.resize(640, 360);
    app.set_javascript_enabled(true);
    app.open_address(&url);
    app.wait_for_load();
    server.join().unwrap();
    assert!(!app.failed && !app.is_loading(), "{}", app.status);
    app
}

#[test]
fn error_event_actual_app_callback_paints_fields_and_keeps_editor_and_link_targets() {
    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let fixture = Fixture(std::env::temp_dir().join(format!(
        "chezcat-error-event-app-{}.html",
        std::process::id()
    )));
    std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Error event ready</title><style>
html,body{margin:0;background:#ffffff}#run{position:absolute;left:20px;top:20px;width:180px;height:32px}#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
#out{position:absolute;left:20px;top:100px;width:400px;height:40px;color:#123456;font-size:24px}#link{display:block;position:absolute;left:20px;top:180px;width:180px;height:36px;background:#204060}
</style></head><body><button id=run type=button>Dispatch event</button><input id=neighbor value=seed><div id=out>Original</div><a id=link href=#destination>Real link</a><div id=destination></div><script>
var out=document.getElementById('out'),failure=new TypeError('Actual error event');
out.addEventListener('error',function(e){if(!(e instanceof ErrorEvent)||e.error!==failure||e.message!==failure.message||e.filename!=='original.js'||e.lineno!==12||e.colno!==4||e.isTrusted||e.target!==out)throw 'real error record';e.preventDefault();this.textContent=e.error.message;document.title='Error event delivered';});
document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'real native button required';if(out.dispatchEvent(new ErrorEvent('error',{message:failure.message,filename:'original.js',lineno:12,colno:4,error:failure,cancelable:true}))!==false)throw 'actual cancellation';};
</script></body></html>"#).unwrap();
    let mut app = App::new();
    app.resize(640, 360);
    app.set_javascript_enabled(true);
    app.open(&fixture.0);
    assert!(!app.failed && !app.is_loading(), "{}", app.status);
    let id = |app: &App, name: &str| {
        (0..app.document.nodes.len())
            .find(|&n| app.document.attr(n, "id") == Some(name))
            .unwrap()
    };
    let neighbor = id(&app, "neighbor");
    let run = id(&app, "run");
    let link = id(&app, "link");
    let control = app
        .page
        .controls
        .iter()
        .find(|c| c.node == neighbor)
        .unwrap();
    let (x, y) = (
        control.x + 12,
        app.content_top() + control.y + 12 - app.scroll,
    );
    app.pointer_down(x, y, false);
    app.pointer_up(x, y);
    app.paste("edited native");
    let value = &app.forms.controls[&neighbor].value;
    let editor = (value.text(), value.cursor, value.anchor, value.offset);
    let control = app.page.controls.iter().find(|c| c.node == run).unwrap();
    let (x, y) = (
        control.x + 12,
        app.content_top() + control.y + 12 - app.scroll,
    );
    app.pointer_down(x, y, false);
    app.pointer_up(x, y);
    assert_eq!(app.document.title, "Error event delivered");
    assert_eq!(
        app.scripting.as_ref().unwrap().error_count(),
        0,
        "{}",
        app.scripting.as_ref().unwrap().report()
    );
    let value = &app.forms.controls[&neighbor].value;
    assert_eq!(
        (value.text(), value.cursor, value.anchor, value.offset),
        editor
    );
    assert_eq!(app.page.link_node_at(40, 195), Some(link));
    assert_eq!(app.page.link_at(40, 195), Some("#destination"));
    let canvas = app.draw();
    assert!((100..140).any(|y| (20..420).any(|x| canvas.pixels
        [(app.content_top() + y - app.scroll) as usize * canvas.width + x as usize]
        == 0x123456)));
}


#[test]
fn window_and_port_transfer_fixed_buffers() {
    let body = r#"<html><head><title>waiting</title></head><body><script>
var channel=new MessageChannel(), trace='', delivered=0, appPassed=false;
function fail(message){document.title='Failed: '+message;throw message;}
function buffer(n){var b=new ArrayBuffer(4);new Uint8Array(b)[0]=n;return b;}
function refuse(routine,name){try{routine();}catch(e){if(e.name===name)return;fail(e.name);}
fail('expected '+name);}
function graph(b){var v=new Uint8Array(b);return {b:b,v:v,again:v};}
function check(e,n){
 if(!e.isTrusted||e.ports.length!==0||e.data.v!==e.data.again||
    e.data.v.buffer!==e.data.b||e.data.v[0]!==n)fail('delivery '+n);
 delivered++;
 if(delivered===4&&appPassed)document.title='Queued fixed buffers delivered';
}
window.onmessage=function(e){
 if(trace!=='microtask')fail('task order');
 if(e.data===9)fail('mismatched origin delivered');
 check(e,delivered===0?11:22);
};
channel.port2.onmessage=function(e){check(e,delivered===2?33:44);};
var a=buffer(1), value=graph(a), options={
 get transfer(){trace+='a';return [a];},
 get targetOrigin(){trace+='b';return '*';}
};
Object.defineProperty(value,'edit',{enumerable:true,get:function(){
 trace+='c';new Uint8Array(a)[0]=11;return true;
}});
postMessage(value,options);
if(!a.detached||trace!=='abc')fail('Window conversion or detachment');
var b=buffer(22), c=buffer(33), d=buffer(44);
postMessage(graph(b),'*',[b]);
channel.port1.postMessage(graph(c),{transfer:[c]});
channel.port1.postMessage(graph(d),[d]);
if(!b.detached||!c.detached||!d.detached)fail('sender still attached');
var other=buffer(9), e=buffer(5);
postMessage(9,'https://other.invalid',[other]);
if(!other.detached)fail('origin detachment');
refuse(function(){postMessage(0,'*',[e,e]);},'DataCloneError');
refuse(function(){channel.port1.postMessage(0,[e,{}]);},'DataCloneError');
if(e.detached)fail('invalid list detached entry');
refuse(function(){channel.port1.postMessage(0,[e,a]);},'DataCloneError');
if(!e.detached)fail('earlier detach rolled back');
var closing=new MessageChannel(), last=buffer(6);
closing.port1.postMessage(graph(last),[last]);
closing.port2.close();
if(!last.detached)fail('closed sender');
Promise.resolve().then(function(){trace='microtask';appPassed=true;});
</script></body></html>"#;
    assert_window_event_report(body, "Queued fixed buffers delivered");
}


#[test]
fn queued_message_port_transfers_wrappers_fifo_and_mixed_backing() {
    let body = r#"<html><head><title>waiting</title></head><body><script>
var pair=new MessageChannel(), spare=new MessageChannel(), carrier=new MessageChannel();
var original=pair.port2, events=0, trace='', startDone=false, retainedEvent;
function fail(message){document.title='Failed: '+message;throw message;}
function stale(){fail('stale wrapper received');}
function refuse(operation){try{operation();}catch(error){if(error.name==='DataCloneError')return;fail(error.name);}
fail('missing DataCloneError');}
function finish(){events++;if(events===4)document.title='Transferred ports delivered';}
original.onmessage=stale;
pair.port1.postMessage('before');
var buffer=new ArrayBuffer(4), view=new Uint8Array(buffer);
view[0]=82;
var payload={port:original, again:original, data:view, map:new Map([[original,spare.port1]])};
window.onmessage=function(e){
 var fresh=e.ports[0];
 if(e.data instanceof MessagePort){
   if(e.data!==fresh||fresh===routed.port2)fail('reentrant routing identity');
   fresh.onmessage=function(m){if(m.data.text!=='reentered')fail('captured endpoint');finish();};
   return;
 }
 if(!e.isTrusted||!Object.isFrozen(e.ports)||e.ports.length!==2||e.ports!==e.ports||
     fresh===original||!(fresh instanceof MessagePort)||e.data.port!==fresh||
     e.data.again!==fresh||e.data.map.get(fresh)!==e.ports[1]||
     e.ports[1]===spare.port1||e.data.data[0]!==82||fresh.onmessage!==null)fail('Window event');
 retainedEvent=e;
 fresh.addEventListener('message',function(message){
   if(!startDone||this!==fresh)fail('queue started early or wrong target');
   trace+=message.data+';';
   if(trace==='before;after;'){
     if(retainedEvent.ports[0]!==fresh||retainedEvent.data.port!==fresh)fail('retained event');
     fresh.postMessage('reply');
     finish();
   }
 });
 Promise.resolve().then(function(){startDone=true;fresh.start();});
};
pair.port1.onmessage=function(e){if(e.data!=='reply')fail('wrong reply');finish();};
postMessage(payload,'*',[buffer,original,spare.port1]);
if(!buffer.detached||pair.port2!==original)fail('sender identity');
original.start();
original.close();
original.postMessage('stale outgoing');
pair.port1.postMessage('after');
var portRoot=new MessageChannel();
carrier.port2.onmessage=function(e){
 if(e.ports.length!==1||e.data!==e.ports[0]||e.data===portRoot.port2)fail('MessagePort event');
 finish();
};
carrier.port1.postMessage(portRoot.port2,[portRoot.port2]);
var routed=new MessageChannel();
routed.port1.postMessage({get text(){
 postMessage(routed.port2,'*',[routed.port2]);
 return 'reentered';
}});
var selfBuffer=new ArrayBuffer(4);
refuse(function(){carrier.port1.postMessage(0,[selfBuffer,carrier.port1]);});
if(selfBuffer.detached)fail('source refusal detached earlier entry');
refuse(function(){postMessage(0,'*',[original]);});
var doomed=new MessageChannel(), doomedBuffer=new ArrayBuffer(4);
doomed.port2.onmessage=stale;
doomed.port1.postMessage(0,[doomed.port2,doomedBuffer]);
if(!doomedBuffer.detached)fail('doomed transfer skipped detachment');
</script></body></html>"#;
    assert_window_event_report(body, "Transferred ports delivered");
}


#[test]
fn structured_clone_transfers_message_ports_and_mixed_graphs() {
    let body = r#"<html><head><title>waiting</title></head><body><script>
var pair=new MessageChannel(), trace='', jobs=0, afterMicro=false;
function fail(message){document.title='Failed: '+message;throw message;}
function refuse(operation){try{operation();}catch(error){if(error.name==='DataCloneError')return;fail(error.name);}
fail('missing DataCloneError');}
function done(){jobs++;if(jobs===2)document.title='Synchronous ports transferred';}
function stale(){fail('old wrapper received a task');}
var old=pair.port2, fixed=new ArrayBuffer(4), view=new Uint8Array(fixed);
view[1]=73;
old.onmessage=stale;
pair.port1.postMessage('first');
var sent={port:old, alias:old, view:view, association:new Map([[old,view]])};
refuse(function(){structuredClone(sent);});
refuse(function(){history.replaceState(sent,'');});
refuse(function(){structuredClone(sent,{transfer:[old,old,fixed]});});
if(fixed.detached)fail('duplicate list detached sender');
var result=structuredClone(sent,{transfer:[old,fixed]});
var fresh=result.port;
if(!fixed.detached||fresh===old||fresh!==result.alias||fresh.onmessage!==null||
   !(fresh instanceof MessagePort)||result.association.get(fresh)!==result.view||
   result.view[1]!==73)fail('mixed clone identity');
old.start();
old.close();
old.postMessage('stale');
pair.port1.postMessage('second');
fresh.addEventListener('message',function(e){
 if(!afterMicro||e.target!==fresh)fail('FIFO activation order');
 trace+=e.data+';';
 if(trace==='first;second;')done();
});
Promise.resolve().then(function(){afterMicro=true;fresh.start();});

var reentrant=new MessageChannel(), previous=reentrant.port2, moved;
var sibling=new ArrayBuffer(4);
reentrant.port1.postMessage('waiting');
refuse(function(){structuredClone({get winner(){
 moved=structuredClone(previous,{transfer:[previous]});
 return true;
}},{transfer:[sibling,previous]});});
if(!sibling.detached||moved===previous||!(moved instanceof MessagePort))fail('ordered reentry');
moved.onmessage=function(e){if(e.data!=='waiting')fail('root port delivery');done();};
</script></body></html>"#;
    assert_window_event_report(body, "Synchronous ports transferred");
}
