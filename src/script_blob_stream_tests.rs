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
fn native_transform_stream_waits_for_read_demand_and_preserves_identity() {
    let (mut page, mut doc, mut forms) = page_with_script(r#"
        var pair = new TransformStream(), chunk = {}, seen = [];
        if (!(pair.readable instanceof ReadableStream) || !(pair.writable instanceof WritableStream) ||
            pair.readable !== pair.readable || pair.writable !== pair.writable)
            throw 'unstable native endpoints';
        var writer = pair.writable.getWriter(), reader = pair.readable.getReader();
        writer.write(chunk).then(function(){seen.push('write');});
    "#);
    inspect(&mut page, &mut doc, &mut forms, r#"
        if (seen.length) throw 'write proceeded without readable demand';
        reader.read().then(function(result){
            if (result.done || result.value !== chunk) throw 'transform changed identity';
            seen.push('read');
        });
    "#);
    inspect(&mut page, &mut doc, &mut forms, r#"
        if (seen.sort().join() !== 'read,write') throw seen.join();
        writer.close().then(function(){seen.push('closed');});
        reader.read().then(function(result){
            if (!result.done) throw 'readable remained open';
            seen.push('done');
        });
    "#);
    inspect(&mut page, &mut doc, &mut forms,
        "if(seen.sort().join() !== 'closed,done,read,write')throw seen.join();");
}

#[test]
fn native_transform_stream_runs_start_transform_and_flush_in_order() {
    let (mut page, mut doc, mut forms) = page_with_script(r#"
        var unblock, steps = [], data = [];
        var hooks = {
            start(c){steps.push('start'); return new Promise(function(resolve){unblock=resolve;});},
            transform(value,c){
                if(this !== hooks) throw 'wrong transform receiver';
                steps.push('transform'); c.enqueue(value * 2);
            },
            flush(c){steps.push('flush'); c.enqueue(9);}
        };
        var pair = new TransformStream(hooks);
        var writer = pair.writable.getWriter(), reader = pair.readable.getReader();
        writer.write(3);
        writer.close();
        function result(value){data.push(value.done ? 'done' : value.value);}
        reader.read().then(result);
        reader.read().then(result);
        reader.read().then(result);
    "#);
    inspect(&mut page, &mut doc, &mut forms, r#"
        if(steps.join() !== 'start' || data.length) throw 'work escaped pending start';
        unblock();
    "#);
    inspect(&mut page, &mut doc, &mut forms, r#"
        if(steps.join() !== 'start,transform,flush' || data.join() !== '6,9,done')
            throw steps.join() + '/' + data.join();
    "#);
}

#[test]
fn native_transform_stream_readable_cancel_errors_the_writer_after_the_hook_settles() {
    let (mut page, mut doc, mut forms) = page_with_script(r#"
        var reason = {}, incoming, finish, seen = [];
        var pair = new TransformStream({cancel(value){
            if (incoming) throw 'cancel called twice';
            incoming = value;
            return new Promise(function(resolve){finish=resolve;});
        }});
        var writer = pair.writable.getWriter();
        function rejected(value){if(value!==reason)throw 'wrong reason';seen.push('rejected');}
        writer.write(42).then(function(){throw 'unexpected write';}, rejected);
        writer.closed.then(function(){throw 'unexpected close';}, rejected);
        pair.readable.cancel(reason).then(function(){seen.push('cancelled');});
    "#);
    inspect(&mut page, &mut doc, &mut forms,
        "if(incoming!==reason||seen.length)throw 'cancel settled early';finish();");
    inspect(&mut page, &mut doc, &mut forms,
        "if(seen.sort().join()!=='cancelled,rejected,rejected')throw seen.join();");
}

#[test]
fn native_transform_stream_abort_hook_rejection_errors_the_reader_by_identity() {
    let (mut page, mut doc, mut forms) = page_with_script(r#"
        var reason = {}, failure = {}, incoming, fail, seen = [];
        var pair = new TransformStream({cancel(value){
            if (incoming) throw 'abort hook called twice';
            incoming = value;
            return new Promise(function(resolve,reject){fail=reject;});
        }});
        var writer = pair.writable.getWriter(), reader = pair.readable.getReader();
        function refused(value){if(value!==failure)throw 'wrong hook failure';seen.push('refused');}
        reader.read().then(function(){throw 'unexpected read';}, refused);
        writer.closed.then(function(){throw 'unexpected close';}, function(value){
            if(value!==reason)throw 'abort lost original reason'; seen.push('closed');
        });
        writer.abort(reason).then(function(){throw 'unexpected abort';}, refused);
    "#);
    inspect(&mut page, &mut doc, &mut forms,
        "if(incoming!==reason||seen.length)throw 'abort settled early';fail(failure);");
    inspect(&mut page, &mut doc, &mut forms,
        "if(seen.sort().join()!=='closed,refused,refused')throw seen.join();");
}

#[test]
fn native_transform_stream_converts_strategy_arguments_before_transformer_members() {
    let (mut page, mut doc, mut forms) = page_with_script(r#"
        var seen = [], reason = {};
        function strategy(name){return {
            get highWaterMark(){seen.push(name+' mark');return {valueOf(){seen.push(name+' value');return 0;}};},
            get size(){seen.push(name+' size');}
        };}
        var transformer = {get readableType(){seen.push('transformer');return 'bytes';}};
        try { new TransformStream(transformer,strategy('write'),strategy('read'));throw 'type accepted'; }
        catch(e){if(!(e instanceof RangeError))throw e;}
        if(seen.join()!=='write mark,write value,write size,read mark,read value,read size,transformer')throw seen.join();
        seen=[];
        try { new TransformStream(transformer,{
            highWaterMark:{valueOf(){seen.push('value');throw reason;}},
            get size(){throw 'size accessed after failed conversion';}
        });throw 'conversion succeeded'; } catch(e){if(e!==reason)throw e;}
    "#);
    inspect(&mut page, &mut doc, &mut forms, "if(seen.join()!=='value')throw seen.join();");
}

#[test]
fn native_transform_stream_close_and_cancel_share_the_pending_flush() {
    let (mut page, mut doc, mut forms) = page_with_script(r#"
        var finish, controller, earlier = {}, seen = [];
        var pair = new TransformStream({
            start(c){controller=c;},
            flush(){seen.push('flush');return new Promise(function(resolve){finish=resolve;});},
            cancel(){throw 'cancel must reuse pending flush';}
        });
        var writer = pair.writable.getWriter();
        writer.close().then(function(){seen.push('closed');},function(){seen.push('close failed');});
    "#);
    inspect(&mut page, &mut doc, &mut forms, r#"
        if(seen.join()!=='flush')throw seen.join();
        pair.readable.cancel(earlier).then(function(){seen.push('cancelled');});
        finish();
    "#);
    inspect(&mut page, &mut doc, &mut forms,
        "if(seen.sort().join()!=='cancelled,closed,flush')throw seen.join();");
}

#[test]
fn native_transform_stream_errors_both_endpoints_on_a_readable_size_failure() {
    let (mut page, mut doc, mut forms) = page_with_script(r#"
        var earlier = {}, seen = [];
        var pair = new TransformStream({}, {}, {highWaterMark:1,size(){throw earlier;}});
        var writer = pair.writable.getWriter();
        function rejected(value){if(value!==earlier)throw 'stream changed size error';seen.push('error');}
        writer.write(1).then(function(){throw 'unexpected write';},rejected);
        writer.closed.then(function(){throw 'unexpected close';},rejected);
    "#);
    inspect(&mut page, &mut doc, &mut forms, r#"
        if(seen.join()!=='error,error')throw seen.join();
        pair.readable.getReader().read().then(function(){throw 'unexpected read';},rejected);
    "#);
    inspect(&mut page, &mut doc, &mut forms,
        "if(seen.join()!=='error,error,error')throw seen.join();");
}

#[test]
fn native_transform_stream_terminate_preserves_buffered_output() {
    let (mut page, mut doc, mut forms) = page_with_script(r#"
        var controller, chunk = {}, seen = [];
        var pair = new TransformStream({start(c){controller=c;c.enqueue(chunk);}});
        var writer = pair.writable.getWriter(), reader = pair.readable.getReader();
        writer.closed.then(function(){throw 'unexpected close';}, function(error){
            if(!(error instanceof TypeError))throw 'terminate did not error the writer';seen.push('error');
        });
        controller.terminate();
        reader.read().then(function(value){if(value.done||value.value!==chunk)throw 'buffer lost';seen.push('chunk');});
        reader.read().then(function(value){if(!value.done)throw 'readable stayed open';seen.push('done');});
    "#);
    inspect(&mut page, &mut doc, &mut forms,
        "if(seen.sort().join()!=='chunk,done,error')throw seen.join();");
}

#[test]
fn readable_stream_tee_preserves_chunk_identity_and_source_lock() {
    let (mut page, mut doc, mut forms) = page_with_script(r#"
        var chunk = {answer:42}, observed = [];
        var source = new ReadableStream({start:function(controller) {
            controller.enqueue(chunk);
            controller.close();
        }});
        source.getReader = function(){throw 'author reader override';};
        var branches = source.tee();
        if (!source.locked || !Array.isArray(branches) || branches.length !== 2 ||
            branches[0] === branches[1]) throw 'tee shape';
        for (var branch of branches) {
            var reader = branch.getReader();
            reader.read().then(function(step) {
                if (step.done || step.value !== chunk) throw 'tee chunk identity';
                observed.push('chunk');
            });
            reader.read().then(function(step) {
                if (!step.done || step.value !== undefined) throw 'tee close';
                observed.push('closed');
            });
        }
    "#);
    inspect(&mut page, &mut doc, &mut forms, r#"
        if (observed.join() !== 'chunk,chunk,closed,closed' || !source.locked)
            throw observed.join();
    "#);
}

#[test]
fn readable_stream_tee_waits_for_both_cancellations_in_branch_order() {
    let (mut page, mut doc, mut forms) = page_with_script(r#"
        var first = {}, second = {}, failure = {}, received, settled = [];
        var source = new ReadableStream({cancel:function(reasons) {
            if (received) throw 'cancelled twice';
            received = reasons;
            return Promise.reject(failure);
        }});
        var branches = source.tee();
        function rejected(reason) {
            if (reason !== failure) throw 'unexpected cancellation reason';
            settled.push('rejected');
        }
        function fulfilled(){throw 'unexpected cancellation fulfillment';}
        branches[1].cancel(second).then(fulfilled, rejected);
    "#);
    inspect(&mut page, &mut doc, &mut forms, r#"
        if (received || settled.length) throw 'cancelled with a surviving branch';
        branches[0].cancel(first).then(fulfilled, rejected);
    "#);
    inspect(&mut page, &mut doc, &mut forms, r#"
        if (!Array.isArray(received) || received.length !== 2 ||
            received[0] !== first || received[1] !== second ||
            settled.join() !== 'rejected,rejected') throw 'combined cancellation';
    "#);
}

#[test]
fn readable_stream_tee_forwards_source_error_and_settles_single_cancel() {
    let (mut page, mut doc, mut forms) = page_with_script(r#"
        var controller, seen = [], failure = {};
        var source = new ReadableStream({start:function(value) {controller = value;}});
        var branches = source.tee();
        branches[0].cancel('only').then(function() {seen.push('cancelled');});
        var reader = branches[1].getReader();
        function rejection(reason) {
            if (reason !== failure) throw 'changed source failure identity';
            seen.push('rejected');
        }
        function fulfillment(){throw 'unexpected tee fulfillment';}
        reader.read().then(fulfillment, rejection);
        reader.closed.then(fulfillment, rejection);
    "#);
    inspect(&mut page, &mut doc, &mut forms, r#"
        if (seen.length) throw 'settled before source error';
        controller.error(failure);
    "#);
    inspect(&mut page, &mut doc, &mut forms, r#"
        if (seen.join() !== 'rejected,rejected,cancelled' || !source.locked)
            throw seen.join();
    "#);
}

#[test]
fn readable_stream_tee_starts_from_already_terminal_sources() {
    let (mut page, mut doc, mut forms) = page_with_script(r#"
        var seen = [], failure = {};
        var closed = new ReadableStream({start(c){c.close();}}).tee();
        var errored = new ReadableStream({start(c){c.error(failure);}}).tee();
        function verifyEnd(result) {
            if (!result.done || result.value !== undefined) throw 'unexpected end record';
            seen.push('closed');
        }
        function verifyError(reason) {
            if (reason !== failure) throw 'wrong initial rejection';
            seen.push('errored');
        }
        for (var i = 0; i < 2; i++) {
            closed[i].getReader().read().then(verifyEnd);
            errored[i].getReader().read().catch(verifyError);
        }
    "#);
    inspect(&mut page, &mut doc, &mut forms,
        "if (seen.sort().join() !== 'closed,closed,errored,errored') throw seen.join();");
}

#[test]
fn readable_stream_tee_retires_pending_demand_on_document_close() {
    let (mut page, mut doc, mut forms) = page_with_script(r#"
        var retained = new ReadableStream(), seen = [];
        var branches = retained.tee();
        var reader = branches[0].getReader();
        reader.read().then(function(){seen.push('read');},function(){seen.push('error');});
        branches[1].cancel('pending').then(function(){seen.push('cancel');});
    "#);
    page.retire_closed_document(&mut doc, &mut forms);
    inspect(&mut page, &mut doc, &mut forms, r#"
        if (retained.locked || seen.length) throw 'retired tee retained work';
    "#);
}

#[test]
fn blob_stream_async_iterator_serializes_source_tasks_and_discards_retired_reads() {
    let (mut page, mut doc, mut forms) = page_with_script(r#"
        var source=new Blob(['B']).stream(), iterator=source.values({preventCancel:true}), result=[];
        iterator.next().then(function(step){
            if(step.done||step.value[0]!==66)throw 'Blob bytes';
            result.push('next');
        });
        iterator.return(19).then(function(step){
            if(!step.done||step.value!==19||source.locked)throw 'Blob return did not release';
            result.push('return');
        });
    "#);
    let first = page.next_fetch_body_read().unwrap();
    inspect(&mut page, &mut doc, &mut forms, "if(result.length||!source.locked)throw 'queued before source task';");
    assert!(page.complete_fetch_body_read(&mut doc, &mut forms, first + 1).is_none());
    let outcome = page.complete_fetch_body_read(&mut doc, &mut forms, first).unwrap();
    assert_eq!(outcome.errors, 0, "{}", page.report());
    inspect(&mut page, &mut doc, &mut forms, "if(result.join()!=='next,return')throw result.join();");

    inspect(&mut page, &mut doc, &mut forms, r#"
        var retiredStream=new Blob(['unused']).stream(), abandoned=retiredStream.values();
        abandoned.next().then(function(){result.push('stale');},function(){result.push('stale');});
    "#);
    let retired = page.next_fetch_body_read().unwrap();
    page.retire_closed_document(&mut doc, &mut forms);
    assert!(page.next_fetch_body_read().is_none());
    assert!(page.complete_fetch_body_read(&mut doc, &mut forms, retired).is_none());
    inspect(&mut page, &mut doc, &mut forms,
        "if(retiredStream.locked||result.includes('stale'))throw 'retired iterator retained authority';");
}

#[test]
fn native_stream_reader_constructors_share_the_blob_lock_and_reader_prototypes() {
    let (mut page, mut doc, mut forms) = page_with_script(r#"
        var DefaultReader=globalThis.ReadableStreamDefaultReader;
        var ByobReader=globalThis.ReadableStreamBYOBReader;
        var stream=new Blob(['Z']).stream(), observed=[];
        function requiresTypeError(operation) {
            try { operation(); } catch(error) {
                if(error instanceof TypeError)return;
                throw error;
            }
            throw 'reader operation unexpectedly succeeded';
        }
        if(DefaultReader.length!==1||ByobReader.length!==1||
           DefaultReader.prototype.constructor!==DefaultReader||
           ByobReader.prototype.constructor!==ByobReader)throw 'reader interfaces';
        requiresTypeError(function(){DefaultReader(stream);});
        requiresTypeError(function(){new ByobReader(Object.create(stream));});
        requiresTypeError(function(){new DefaultReader();});
        if(stream.locked)throw 'refusal acquired the lock';
        var defaultReader=new DefaultReader(stream);
        if(!stream.locked||!(defaultReader instanceof DefaultReader)||
           !(defaultReader.closed instanceof Promise))throw 'constructed default reader';
        requiresTypeError(function(){new ByobReader(stream);});
        requiresTypeError(function(){stream.getReader();});
        defaultReader.releaseLock();
        var fromMethod=stream.getReader();
        if(Object.getPrototypeOf(fromMethod)!==DefaultReader.prototype)throw 'getReader identity';
        fromMethod.releaseLock();

        class SubReader extends ByobReader {}
        var reader=new SubReader(stream), input=new Uint8Array(1);
        if(!(reader instanceof SubReader)||!(reader instanceof ByobReader)||!stream.locked)
            throw 'constructed BYOB subclass';
        reader.read(input).then(function(result){
            if(result.done||result.value[0]!==90)throw 'BYOB payload';
            observed.push('bytes');
            reader.releaseLock();
        });
        if(!input.buffer.detached)throw 'BYOB input retained';
    "#);
    while let Some(ticket) = page.next_fetch_body_read() {
        let result = page.complete_fetch_body_read(&mut doc, &mut forms, ticket).unwrap();
        assert_eq!(result.errors, 0, "{}", page.report());
    }
    inspect(&mut page, &mut doc, &mut forms,
        "if(stream.locked||observed.join()!=='bytes')throw 'reader completion and release';");
}

#[test]
fn blob_byob_reads_transfer_full_buffers_and_preserve_view_shape_at_eof() {
    let (mut page, mut doc, mut forms) = page_with_script(r#"
        var stream=new Blob([new Uint8Array([1,2,3,4,5,6])]).stream(), trace=[];
        var reader=stream.getReader({mode:'byob'}), first=new ArrayBuffer(8);
        var bytes=new Uint8Array(first);
        bytes[0]=77;bytes[7]=88;
        if(!stream.locked||reader.read.length!==1||
           Object.prototype.toString.call(reader)!=='[object ReadableStreamBYOBReader]')
            throw 'BYOB brand or lock';
        reader.read(new Uint16Array(first,2,2),{min:2}).then(function(result){
            var view=result.value, copied=new Uint8Array(view.buffer);
            if(result.done||!(view instanceof Uint16Array)||view.length!==2||view.byteOffset!==2||
               copied[0]!==77||copied[2]!==1||copied[5]!==4||copied[7]!==88)
                throw 'typed transfer range';
            trace.push('typed');
        });
        if(!first.detached)throw 'input buffer still attached';
        var second=new ArrayBuffer(6), third=new ArrayBuffer(2);
        reader.read(new DataView(second,1,4),{min:3}).then(function(result){
            if(!result.done||!(result.value instanceof DataView)||result.value.byteOffset!==1||
               result.value.byteLength!==2||result.value.getUint8(0)!==5||result.value.getUint8(1)!==6)
                throw 'partial aligned close';
            trace.push('partial');
        });
        reader.read(new Uint8Array(third,1,1)).then(function(result){
            if(!result.done||!(result.value instanceof Uint8Array)||result.value.byteOffset!==1||
               result.value.byteLength!==0||result.value.buffer.byteLength!==2)
                throw 'queued empty view';
            trace.push('empty');
        });
        if(!second.detached||!third.detached)throw 'queued input buffers still attached';
        Promise.resolve().then(function(){trace.push('microtask');});
    "#);
    inspect(&mut page, &mut doc, &mut forms, "if(trace.join()!=='microtask')throw trace.join();");
    while let Some(ticket) = page.next_fetch_body_read() {
        let result = page.complete_fetch_body_read(&mut doc, &mut forms, ticket).unwrap();
        assert_eq!(result.errors, 0, "{}", page.report());
    }
    inspect(&mut page, &mut doc, &mut forms,
        "if(trace.join()!=='microtask,typed,partial,empty')throw trace.join();");
}

#[test]
fn blob_byob_refusal_and_release_do_not_consume_source_bytes() {
    let (mut page, mut doc, mut forms) = page_with_script(r#"
        var stream=new Blob(['Q']).stream(), reader=stream.getReader({mode:'byob'}), trace=[];
        var refused=new Uint8Array(1), admitted=new Uint8Array(1), buffer=admitted.buffer;
        reader.read(refused,{min:2}).catch(function(e){
            if(!(e instanceof RangeError))throw e;
            trace.push('range');
        });
        if(refused.buffer.detached)throw 'refusal detached';
        reader.read(admitted).catch(function(e){
            if(!(e instanceof TypeError))throw e;
            trace.push('released');
        });
        if(!buffer.detached)throw 'admission did not detach';
        reader.releaseLock();
        stream.getReader().read().then(function(result){
            if(result.done||result.value[0]!==81)throw 'released BYOB consumed bytes';
            trace.push('replacement');
        });
    "#);
    while let Some(ticket) = page.next_fetch_body_read() {
        let result = page.complete_fetch_body_read(&mut doc, &mut forms, ticket).unwrap();
        assert_eq!(result.errors, 0, "{}", page.report());
    }
    inspect(&mut page, &mut doc, &mut forms,
        "if(trace.join()!=='range,released,replacement')throw trace.join();");
}

#[test]
fn blob_byob_cancel_and_incomplete_element_retire_the_transferred_storage() {
    let (mut page, mut doc, mut forms) = page_with_script(r#"
        var trace=[], cancelled=new Blob(['keep private']).stream().getReader({mode:'byob'});
        var pending=new Uint8Array(8), pendingBuffer=pending.buffer;
        cancelled.read(pending).then(function(result){
            if(!result.done||result.value!==undefined)throw 'cancel delivered a view';
            trace.push('cancelled');
        });
        if(!pendingBuffer.detached)throw 'cancel input was not transferred';
        cancelled.cancel().then(function(){trace.push('cancel returned');});
        var short=new Blob(['x']).stream().getReader({mode:'byob'});
        short.closed.catch(function(error){
            if(!(error instanceof TypeError))throw error;
            trace.push('closed error');
        });
        short.read(new Uint16Array(1)).catch(function(error){
            if(!(error instanceof TypeError))throw error;
            trace.push('element error');
        });
    "#);
    let ticket = page.next_fetch_body_read().unwrap();
    let result = page.complete_fetch_body_read(&mut doc, &mut forms, ticket).unwrap();
    assert_eq!(result.errors, 0, "{}", page.report());
    assert!(page.next_fetch_body_read().is_none());
    inspect(&mut page, &mut doc, &mut forms, r#"
        if(trace.join()!=='cancelled,cancel returned,closed error,element error')throw trace.join();
        var remaining=new Uint8Array(1);
        short.read(remaining).catch(function(error){
            if(!(error instanceof TypeError))throw error;
            trace.push('prior error');
        });
        if(remaining.buffer.detached)throw 'errored stream detached input';
    "#);
    inspect(&mut page, &mut doc, &mut forms, "if(trace[4]!=='prior error')throw trace.join();");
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
