//! Dataset native mutation observations feed actual App paint and preserve adjacent controls.
use super::*;
#[test]
fn attribute_list_presence_actual_app_trusted_task_observer_paint_editor_and_link_targets() {
    use std::io::{Read,Write};
    let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();listener.set_nonblocking(true).unwrap();
    let url=format!("http://127.0.0.1:{}/",listener.local_addr().unwrap().port());
    let worker=std::thread::spawn(move || {
      let deadline=std::time::Instant::now()+std::time::Duration::from_secs(10);
      loop {match listener.accept(){
       Ok((mut stream,_))=>{stream.set_nonblocking(false).unwrap();stream.set_read_timeout(Some(std::time::Duration::from_secs(3))).unwrap();let mut request=[0;8192];let n=stream.read(&mut request).unwrap();assert!(n>0);let body=r#"<!doctype html><html><head><title>Attribute list presence ready</title><style>
html,body{margin:0;background:#ffffff}#run{position:absolute;left:20px;top:20px;width:180px;height:32px}#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
#out{position:absolute;left:20px;top:100px;width:400px;height:40px;color:#123456;font-size:24px}#link{display:block;position:absolute;left:20px;top:180px;width:180px;height:36px;background:#204060}
</style></head><body><button id=run type=button>Dispatch event</button><input id=neighbor value=seed><div id=out>Original</div><a id=link href=#destination>Real link</a><div id=destination></div><script>
var out=document.getElementById('out');
document.getElementById('run').onclick=function(e){
 var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var child=frame.contentDocument,has=Element.prototype.hasAttributes;if(child.body.hasAttributes()!==false||has.call(child.head)!==false||frame.contentWindow.Element.prototype.hasAttributes.call(out)!==true)throw 'actual child attribute presence';
 var mainNames=Element.prototype.getAttributeNames,childNames=frame.contentWindow.Element.prototype.getAttributeNames;
 if(child.body.getAttributeNames().length||mainNames.call(child.head).length||childNames.call(out).join(',')!=='id')throw 'actual child attribute names';
 var mainGet=Element.prototype.getAttributeNS,childGet=frame.contentWindow.Element.prototype.getAttributeNS,childHas=frame.contentWindow.Element.prototype.hasAttributeNS;
 if(child.body.hasAttributeNS(null,'missing')||child.body.getAttributeNS('','missing')!==null||mainGet.call(child.head,null,'missing')!==null||!childHas.call(out,null,'id')||childGet.call(out,null,'id')!=='out')throw 'actual child namespace reads';
 if(child.body.hasAttribute('missing')||child.body.getAttribute('missing')!==null||Element.prototype.getAttribute.call(child.head,'missing')!==null||frame.contentWindow.Element.prototype.getAttribute.call(out,'ID')!=='out'||!frame.contentWindow.Element.prototype.hasAttribute.call(out,'ID'))throw 'actual child qualified reads';
 if(!e.isTrusted)throw 'native trigger required';if(!out.hasAttributes())throw 'actual output attribute list';var probe=document.createElement('span');if(probe.hasAttributes())throw 'actual empty native list';probe.setAttributeNS(null,'data-x\ud800','raw\udfff');if(!probe.hasAttributes())throw 'actual native list';delete probe.dataset['x\ud800'];if(probe.hasAttributes())throw 'actual last native removal';
 var getter=Object.getOwnPropertyDescriptor(HTMLElement.prototype,'dataset').get,data=getter.call(out);out.setAttributeNS(null,'data-raw\ud800-name','native\udfff');if(data['raw\ud800Name']!=='native\udfff'||data['raw\ufffdName']!==undefined)throw 'actual raw dataset read';if(!('raw\ud800Name' in data)||!Object.hasOwn(data,'raw\ud800Name')||!Object.prototype.propertyIsEnumerable.call(data,'raw\ud800Name'))throw 'actual raw presence';var desc=Object.getOwnPropertyDescriptor(data,'raw\ud800Name');if(!desc||desc.value!=='native\udfff'||!desc.writable||!desc.enumerable||!desc.configurable)throw 'actual raw descriptor';var rawWatch=new MutationObserver(function(){});rawWatch.observe(out,{attributes:true,attributeOldValue:true});if(!delete data['raw\ud800Name']||Object.hasOwn(data,'raw\ud800Name'))throw 'actual raw removal';var rawRecords=rawWatch.takeRecords();if(rawRecords.length!==1||rawRecords[0].target!==out||rawRecords[0].attributeName!=='data-raw\ud800-name'||rawRecords[0].oldValue!=='native\udfff')throw 'actual raw native record';rawWatch.disconnect();if(out.hasAttributeNS(null,'data-raw\ud800-name'))throw 'actual native absence';out.setAttributeNS('urn:presence','p:live','value');if(!out.hasAttributeNS('urn:presence','live')||out.hasAttributeNS('urn:presence','p:live'))throw 'actual native presence';out.removeAttributeNS('urn:presence','live');if(data!==out.dataset||Object.hasOwn(out,'dataset'))throw 'actual canonical getter';if(!(data instanceof DOMStringMap)||Object.getPrototypeOf(data)!==DOMStringMap.prototype||data.constructor!==DOMStringMap)throw 'actual native interface';DOMStringMap.prototype.authorLabel='inherited';if(data.authorLabel!=='inherited'||out.hasAttribute('data-author-label'))throw 'author prototype is not backing';
 var watch=new MutationObserver(function(records){if(records.length!==2||records[0].target!==out||records[0].attributeName!=='data-status'||records[0].oldValue!==null||records[1].oldValue!=='Native dataset'||out.hasAttribute('data-status'))throw 'actual dataset native records';out.textContent='Native dataset';document.title='Attribute list presence delivered';});watch.observe(out,{attributes:true,attributeOldValue:true});out.dataset.status='Native dataset';delete out.dataset.status;

};
</script></body></html>"#;write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();return;},
       Err(e) if e.kind()==std::io::ErrorKind::WouldBlock=>{assert!(std::time::Instant::now()<deadline,"loopback request timeout");std::thread::sleep(std::time::Duration::from_millis(2));},
       Err(e)=>panic!("loopback: {e}")
      }}
    });
    let mut app = App::new();
    app.resize(640, 360);
    app.set_javascript_enabled(true);
    app.open_address(&url);app.wait_for_load();
    assert!(!app.failed && !app.is_loading(), "{}", app.status);
    worker.join().unwrap();
    let id = |app: &App, name: &str| {
        (0..app.document.nodes.len())
            .find(|&n| app.document.attr(n, "id") == Some(name))
            .unwrap()
    };
    let original = (app.raw.clone(),app.location.clone(),app.script_epoch);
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
    assert_eq!(app.document.title, "Attribute list presence delivered","{}",app.scripting.as_ref().unwrap().report());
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
    assert_eq!((app.raw.clone(),app.location.clone(),app.script_epoch),original);
    let canvas = app.draw();
    assert!((100..140).any(|y| (20..420).any(|x| canvas.pixels
        [(app.content_top() + y - app.scroll) as usize * canvas.width + x as usize]
        == 0x123456)));
}
