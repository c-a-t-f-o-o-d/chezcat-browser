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
refuses(function(){postMessage('nonempty','*',[{}]);},'NotSupportedError');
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
if(typeof child.postMessage!=='undefined')throw 'unqualified child entry';
refuses(function(){child.Function('send','send("child","*");')(window.postMessage);},'TypeError');
if(conversion!=='transfer;origin;'||messages!==0)throw 'wrong conversion or synchronous delivery';
queueMicrotask(function(){trace='initial;';});
</script></body></html>"#;
    assert_window_event_report(body, "Main Window messages delivered");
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
fn window_structured_clone_rebuilds_supported_graph_and_refuses_transfer() {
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
refuses(function(){structuredClone(buffer,{transfer:[buffer]});},'NotSupportedError');
if(buffer.byteLength!==4||structuredClone({value:11}).value!==11)throw 'refusal damaged later clone';
document.title='Window structured clone completed';
</script></body></html>"#;
    assert_window_event_report(body, "Window structured clone completed");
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
