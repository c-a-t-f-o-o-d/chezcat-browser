use super::*;

#[test]
fn custom_html_inner_text_writes_real_child_text() {
    let mut doc=crate::html::parse("<yt-attributed-string id=custom>Before</yt-attributed-string><input id=neighbor value=kept>");
    doc.scripting_enabled=true;
    let mut forms=Forms::new(&doc);
    let mut page=Page::for_test();
    assert_eq!(page.start(&mut doc,&mut forms,&[]).errors,0,"{}",page.report());
    let result=page.console_eval(&mut doc,&mut forms,r#"
var custom=document.getElementById('custom'), old=custom.firstChild, neighbor=document.getElementById('neighbor');
if(custom.innerText!=='Before'||old.data!=='Before'||neighbor.value!=='kept')throw 'original text';
var descriptor=Object.getOwnPropertyDescriptor(HTMLElement.prototype,'innerText');
if(!descriptor||typeof descriptor.get!=='function'||typeof descriptor.set!=='function'||Object.hasOwn(custom,'innerText'))throw 'native accessor';
var observer=new MutationObserver(function(){});observer.observe(custom,{childList:true});
custom.innerText='After';
var record=observer.takeRecords();
if(custom.innerText!=='After')throw 'innerText readback';
if(custom.textContent!=='After')throw 'textContent readback';
if(custom.firstChild===old)throw 'old Text identity';
if(old.data!=='Before'||old.parentNode!==null)throw 'old Text detachment';
if(custom.firstChild.data!=='After')throw 'new Text data';
if(record.length!==1)throw 'observer record count';
if(record[0].type!=='childList'||record[0].target!==custom)throw 'observer record shape';
if(neighbor.value!=='kept')throw 'neighbor changed';
"#);
    assert_eq!(result.errors,0,"{}",page.report());
}
