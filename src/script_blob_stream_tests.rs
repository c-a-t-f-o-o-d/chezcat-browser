use super::*;

fn page_with_script(source: &str) -> (Page, Document, Forms) {
    let mut doc = crate::html::parse("<!doctype html><body></body>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::with_limits(crate::javascript::limits::BROWSER);
    let result = page.start(&mut doc, &mut forms, &[Script {
        node: 0,
        label: "Blob byte stream fixture".into(),
        source: source.into(),
    }]);
    assert_eq!(result.errors, 0, "{}", page.report());
    (page, doc, forms)
}

fn inspect(page: &mut Page, doc: &mut Document, forms: &mut Forms, source: &str) {
    let result = page.console_eval(doc, forms, source);
    assert_eq!(result.errors, 0, "{}", page.report());
}

#[test]
fn blob_stream_queues_independent_chunks_after_the_microtask_checkpoint() {
    let (mut page, mut doc, mut forms) = page_with_script(r#"
        var input=new Uint8Array(4097), trace=[];
        input[0]=255; input[4095]=88; input[4096]=91;
        var part=new File([input],'opaque.bin'), first=part.stream(), second=part.stream();
        input[0]=13;
        if (first===second||first.locked||second.locked||Blob.prototype.stream.length!==0)
            throw 'stream identities';
        var brand=false;
        try { Blob.prototype.stream.call({}); } catch(e) { brand=e instanceof TypeError; }
        if (!brand) throw 'stream brand';
        var a=first.getReader(), b=second.getReader();
        if (!first.locked||!second.locked) throw 'default lock';
        a.read().then(function(result){
            if (result.done||!(result.value instanceof Uint8Array)||result.value.length!==4096||
                result.value[0]!==255||result.value[4095]!==88) throw 'first chunk';
            result.value[0]=17;
            trace.push('first');
        });
        b.read().then(function(result){
            if (result.done||result.value[0]!==255) throw 'independent snapshot';
            trace.push('other');
        });
        a.read().then(function(result){
            if (result.done||result.value.length!==1||result.value[0]!==91) throw 'last chunk';
            trace.push('last');
        });
        a.read().then(function(result){
            if (!result.done||result.value!==undefined) throw 'EOF';
            trace.push('EOF');
        });
        Promise.resolve().then(function(){trace.push('microtask');});
    "#);
    inspect(&mut page, &mut doc, &mut forms, "if(trace.join()!=='microtask') throw trace.join();");
    for expected in ["microtask,first", "microtask,first,other", "microtask,first,other,last,EOF"] {
        let ticket = page.next_fetch_body_read().unwrap();
        assert!(page.complete_fetch_body_read(&mut doc, &mut forms, ticket + 1).is_none());
        let result = page.complete_fetch_body_read(&mut doc, &mut forms, ticket).unwrap();
        assert_eq!(result.errors, 0, "{}", page.report());
        inspect(&mut page, &mut doc, &mut forms, &format!("if(trace.join()!=='{expected}') throw trace.join();"));
    }
    assert!(page.next_fetch_body_read().is_none());
}

#[test]
fn blob_stream_release_cancel_and_document_retirement_reject_stale_delivery() {
    let (mut page, mut doc, mut forms) = page_with_script(r#"
        var stream=new Blob(['Q']).stream(), reader=stream.getReader(), trace=[];
        reader.read().catch(function(e){ if(!(e instanceof TypeError)) throw e; trace.push('released'); });
    "#);
    let released = page.next_fetch_body_read().unwrap();
    inspect(&mut page, &mut doc, &mut forms, r#"
        reader.releaseLock();
        if (stream.locked) throw 'release lock';
        reader=stream.getReader();
        reader.read().then(function(result){
            if (result.done||result.value[0]!==81) throw 'release consumed input';
            trace.push('replacement');
        });
    "#);
    let replacement = page.next_fetch_body_read().unwrap();
    assert_ne!(released, replacement);
    assert!(page.complete_fetch_body_read(&mut doc, &mut forms, released).is_none());
    let result = page.complete_fetch_body_read(&mut doc, &mut forms, replacement).unwrap();
    assert_eq!(result.errors, 0, "{}", page.report());
    inspect(&mut page, &mut doc, &mut forms, r#"
        if (trace.join()!=='released,replacement') throw trace.join();
        var cancelled=new Blob(['discarded']).stream(), lock=cancelled.getReader();
        lock.read().then(function(result){
            if (!result.done||result.value!==undefined) throw 'cancel delivered bytes';
            trace.push('cancelled');
        });
        cancelled.cancel().catch(function(e){ if(!(e instanceof TypeError)) throw e; trace.push('locked'); });
    "#);
    let cancelled = page.next_fetch_body_read().unwrap();
    inspect(&mut page, &mut doc, &mut forms, "lock.cancel().then(function(){trace.push('done');});");
    assert!(page.next_fetch_body_read().is_none());
    assert!(page.complete_fetch_body_read(&mut doc, &mut forms, cancelled).is_none());
    inspect(&mut page, &mut doc, &mut forms, r#"
        if (trace.join()!=='released,replacement,locked,cancelled,done') throw trace.join();
        new Blob(['retired']).stream().getReader().read().then(function(){trace.push('retired');});
    "#);
    let retired = page.next_fetch_body_read().unwrap();
    page.retire_closed_document(&mut doc, &mut forms);
    assert!(page.next_fetch_body_read().is_none());
    assert!(page.complete_fetch_body_read(&mut doc, &mut forms, retired).is_none());
    inspect(&mut page, &mut doc, &mut forms, "if(trace.includes('retired')) throw trace.join();");
}

#[test]
fn blob_stream_terminal_reads_survive_reentrant_release_and_keep_unrelated_work() {
    let (mut page, mut doc, mut forms) = page_with_script(r#"
        var stream=new Blob(['discarded']).stream(), reader=stream.getReader(), trace=[];
        reader.read().then(function(result){trace.push(result.done?'first':'data');},
            function(){trace.push('first rejected');});
        new Response('unrelated').blob().then(function(){trace.push('unrelated');});
        reader.read().then(function(result){trace.push(result.done?'second':'data');},
            function(){trace.push('second rejected');});
    "#);
    let stale = page.next_fetch_body_read().unwrap();
    inspect(&mut page, &mut doc, &mut forms, r#"
        Object.defineProperty(Object.prototype,'then',{configurable:true,get:function(){
            if(this.done===true&&stream.locked) {
                trace.push('getter');
                reader.releaseLock();
            }
            return undefined;
        }});
        reader.cancel();
        delete Object.prototype.then;
        if(stream.locked) throw 'release was not reentrant';
    "#);
    inspect(&mut page, &mut doc, &mut forms, "if(trace.join()!=='getter,first,second') throw trace.join();");
    let unrelated = page.next_fetch_body_read().unwrap();
    assert_ne!(stale, unrelated);
    assert!(page.complete_fetch_body_read(&mut doc, &mut forms, stale).is_none());
    let result = page.complete_fetch_body_read(&mut doc, &mut forms, unrelated).unwrap();
    assert_eq!(result.errors, 0, "{}", page.report());
    assert!(page.next_fetch_body_read().is_none());
    inspect(&mut page, &mut doc, &mut forms, "if(trace.join()!=='getter,first,second,unrelated') throw trace.join();");
}

#[test]
fn blob_whole_read_methods_share_file_task_order_and_independent_results() {
    let (mut page, mut doc, mut forms) = page_with_script(r#"
        var trace=[], input=new Uint8Array(4100), firstBytes, buffer;
        input.fill(65);
        input[0]=239; input[1]=187; input[2]=191;
        input[4095]=226; input[4096]=130; input[4097]=172; input[4098]=255;
        var blob=new File([input],'chunk.bin',{type:'text/plain; charset=windows-1252'});
        input[4095]=17;
        blob.stream=function(){throw 'author stream override';};
        Blob.prototype.text.call({}).catch(function(error){
            if(!(error instanceof TypeError)) throw error;
            trace.push('brand');
        });
        blob.text().then(function(text){
            if(text.length!==4095||text.charCodeAt(4092)!==8364||text.charCodeAt(4093)!==65533)
                throw 'UTF-8 across chunks';
            trace.push('text');
        });
        new Response('fetch').blob().then(function(result){
            if(result.size!==5) throw 'Fetch result';
            trace.push('fetch');
        });
        blob.bytes().then(function(bytes){
            if(!(bytes instanceof Uint8Array)||bytes.length!==4100||bytes[4095]!==226)
                throw 'Uint8Array result';
            firstBytes=bytes;
            firstBytes[4095]=73;
            trace.push('bytes');
        });
        blob.arrayBuffer().then(function(result){
            if(!(result instanceof ArrayBuffer)||result.byteLength!==4100||
                result===firstBytes.buffer||new Uint8Array(result)[4095]!==226)
                throw 'independent ArrayBuffer';
            buffer=result;
            trace.push('buffer');
        });
        new Blob().bytes().then(function(bytes){
            if(!(bytes instanceof Uint8Array)||bytes.length!==0) throw 'empty bytes';
            trace.push('empty');
        });
        Promise.resolve().then(function(){trace.push('microtask');});
    "#);
    inspect(&mut page, &mut doc, &mut forms, "if(trace.join()!=='brand,microtask') throw trace.join();");
    let first = page.next_fetch_body_read().unwrap();
    let result = page.complete_fetch_body_read(&mut doc, &mut forms, first).unwrap();
    assert_eq!(result.errors, 0, "{}", page.report());
    assert!(page.complete_fetch_body_read(&mut doc, &mut forms, first).is_none());
    inspect(&mut page, &mut doc, &mut forms, "if(trace.join()!=='brand,microtask') throw trace.join();");
    for _ in 0..7 {
        let ticket = page.next_fetch_body_read().unwrap();
        let result = page.complete_fetch_body_read(&mut doc, &mut forms, ticket).unwrap();
        assert_eq!(result.errors, 0, "{}", page.report());
    }
    assert!(page.next_fetch_body_read().is_none());
    inspect(&mut page, &mut doc, &mut forms, r#"
        if(trace.join()!=='brand,microtask,fetch,empty,text,bytes,buffer') throw trace.join();
        if(firstBytes[4095]!==73||new Uint8Array(buffer)[4095]!==226) throw 'storage alias';
    "#);
}

#[test]
fn blob_whole_read_retirement_discards_partially_read_file() {
    let (mut page, mut doc, mut forms) = page_with_script(r#"
        var trace=[];
        new File([new Uint8Array(4097)],'retired.bin').bytes().then(
            function(){trace.push('resolved');}, function(){trace.push('rejected');});
    "#);
    let first = page.next_fetch_body_read().unwrap();
    let result = page.complete_fetch_body_read(&mut doc, &mut forms, first).unwrap();
    assert_eq!(result.errors, 0, "{}", page.report());
    let remaining = page.next_fetch_body_read().unwrap();
    assert_ne!(first, remaining);
    page.retire_closed_document(&mut doc, &mut forms);
    assert!(page.next_fetch_body_read().is_none());
    assert!(page.complete_fetch_body_read(&mut doc, &mut forms, first).is_none());
    assert!(page.complete_fetch_body_read(&mut doc, &mut forms, remaining).is_none());
    inspect(&mut page, &mut doc, &mut forms, "if(trace.length) throw trace.join();");
}
