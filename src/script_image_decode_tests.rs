use super::*;

type Opened = (Document, Forms, Page);

fn opened(markup: &str) -> Opened {
    let mut doc = crate::html::parse(&format!("<!doctype html><body>{markup}</body>"));
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::for_test();
    page.set_location(&crate::navigation::address("https://images.test/", &crate::navigation::Location::home()).unwrap());
    let start = page.start(&mut doc, &mut forms, &[]);
    assert_eq!(start.errors, 0, "{}", page.report());
    page.take_image_changes();
    let mut opened = (doc, forms, page);
    run(&mut opened, "var seen='';function hear(name,promise){promise.then(function(value){seen+=' '+name+':'+value},function(error){seen+=' '+name+':'+error.name+(error instanceof DOMException)})}");
    opened
}

fn run(page: &mut Opened, source: &str) {
    let (doc, forms, realm) = page;
    let outcome = realm.console_eval(doc, forms, source);
    assert_eq!(outcome.errors, 0, "{source}: {}", realm.report());
}

/// Run the tasks that are due.
fn tasks(page: &mut Opened) {
    let (doc, forms, realm) = page;
    while let Some(outcome) = realm.poll_timer(doc, forms) { assert_eq!(outcome.errors, 0, "{}", realm.report()); }
}

#[track_caller]
fn seen(page: &mut Opened, expected: &str) {
    tasks(page);
    run(page, &format!("if(seen!=={expected:?})throw 'seen'+seen;seen='';"));
}

/// Answer all requests, in their order.
fn answer(page: &mut Opened, success: bool) {
    for request in page.2.take_image_changes().2 { page.2.settle_dynamic_image(&request, success); }
}

#[test]
fn a_promise_follows_the_file_that_the_image_has_chosen() {
    let mut page = opened("<img id=i>");
    run(&mut page, "var i=new Image;i.src='/a';hear('a',i.decode());hear('b',i.decode());");
    seen(&mut page, "");
    answer(&mut page, true);
    seen(&mut page, " a:undefined b:undefined");
    run(&mut page, "hear('again',i.decode());");
    seen(&mut page, " again:undefined");
    run(&mut page, "i.src='/missing';hear('missing',i.decode());");
    answer(&mut page, false);
    seen(&mut page, " missing:EncodingErrortrue");
    run(&mut page, "hear('broken',i.decode());hear('none',new Image().decode());i.src='';hear('empty',i.decode());");
    answer(&mut page, false);
    seen(&mut page, " broken:EncodingErrortrue none:EncodingErrortrue empty:EncodingErrortrue");
    // In the document the same holds.
    run(&mut page, "var d=document.getElementById('i');d.src='/d';hear('d',d.decode());");
    answer(&mut page, true);
    seen(&mut page, " d:undefined");
}

#[test]
fn a_change_of_the_image_ends_the_calls_before_it_only() {
    let mut page = opened("<div id=box></div><picture><source id=s srcset=/s><img id=i></picture>");
    for (what, before, change) in [
        ("src", "var i=new Image;i.src='/a';", "i.src='/b';"),
        ("srcset", "var i=new Image;i.srcset='/a 1x';", "i.srcset='/b 1x';"),
        ("src in the document", "var i=new Image;document.body.append(i);i.src='/a';", "i.src='/b';"),
        ("a source", "var i=document.getElementById('i'),s=document.getElementById('s');s.srcset='/a';", "s.srcset='/b';"),
        ("an attribute", "var i=new Image;i.src='/a';", "i.setAttribute('crossorigin','');"),
    ] {
        run(&mut page, &format!("{before}hear('one',i.decode());{change}hear('two',i.decode());"));
        answer(&mut page, true);
        seen(&mut page, " one:EncodingErrortrue two:undefined");
        // The same when the first call waits for its file already.
        run(&mut page, &format!("{before}hear('one',i.decode());"));
        run(&mut page, &format!("{change}hear('two',i.decode());"));
        answer(&mut page, true);
        tasks(&mut page);
        run(&mut page, &format!("if(seen!==' one:EncodingErrortrue two:undefined')throw {what:?}+seen;seen='';"));
    }
    // To enter the document is no change of the file.
    run(&mut page, "var i=new Image;i.src='/a';hear('in',i.decode());document.getElementById('box').append(i);");
    answer(&mut page, true);
    seen(&mut page, " in:undefined");
}

#[test]
fn a_page_that_stops_and_documents_without_a_window_give_errors() {
    let mut page = opened("");
    run(&mut page, "var i=new Image;i.src='/a';hear('stopped',i.decode());window.stop();");
    seen(&mut page, " stopped:EncodingErrortrue");
    run(&mut page, "var other=document.implementation.createHTMLDocument('').createElement('img');other.src='/a';hear('other',other.decode());\
        var t=document.createElement('template');t.innerHTML='<img src=/a>';hear('template',t.content.firstChild.decode());");
    assert!(page.2.take_image_changes().2.is_empty());
    seen(&mut page, " other:EncodingErrortrue template:EncodingErrortrue");
}

#[test]
fn a_call_takes_a_task_and_keeps_its_order() {
    let mut page = opened("");
    run(&mut page, "var i=new Image;i.src='/a';");
    answer(&mut page, true);
    run(&mut page, "var p=i.decode();if(!(p instanceof Promise)||p===i.decode())throw 'promise';\
        hear('1',i.decode().then(function(){Promise.resolve().then(function(){seen+=' between'})}));hear('2',i.decode());Promise.resolve().then(function(){seen+=' microtask'});seen+=' script';");
    seen(&mut page, " script microtask between 1:undefined 2:undefined");
}

#[test]
fn the_members_belong_to_the_interface() {
    let mut page = opened("<img id=i crossorigin=USE-CREDENTIALS referrerpolicy=Origin>");
    run(&mut page, "var i=document.getElementById('i'),own=HTMLImageElement.prototype,b=new Image;\
        ['crossOrigin','referrerPolicy'].forEach(function(name){var d=Object.getOwnPropertyDescriptor(own,name);if(!d||!d.get||!d.set||!d.enumerable||i.hasOwnProperty(name))throw name});\
        var d=Object.getOwnPropertyDescriptor(own,'decode');if(typeof d.value!=='function'||d.value.length!==0||d.value.name!=='decode'||i.decode!==d.value||'decode' in document.body)throw 'decode';\
        if(i.crossOrigin!=='use-credentials'||i.referrerPolicy!=='origin')throw i.crossOrigin+i.referrerPolicy;\
        if(b.crossOrigin!==null||b.referrerPolicy!=='')throw 'missing';\
        b.crossOrigin='';if(b.crossOrigin!=='anonymous'||b.getAttribute('crossorigin')!=='')throw 'empty';\
        b.crossOrigin='Other';if(b.crossOrigin!=='anonymous'||b.getAttribute('crossorigin')!=='Other')throw 'other';\
        b.crossOrigin=null;if(b.crossOrigin!==null||b.hasAttribute('crossorigin'))throw 'null';\
        b.crossOrigin='x';b.crossOrigin=undefined;if(b.hasAttribute('crossorigin'))throw 'undefined';\
        b.referrerPolicy='no-referrer';if(b.referrerPolicy!=='no-referrer')throw 'policy';\
        b.referrerPolicy=null;if(b.referrerPolicy!==''||b.getAttribute('referrerpolicy')!=='null')throw 'text';\
        var o=document.implementation.createHTMLDocument('').createElement('img');o.crossOrigin='';o.referrerPolicy='origin';if(o.crossOrigin!=='anonymous'||o.referrerPolicy!=='origin')throw 'other document';\
        var wrong=0;try{Object.getOwnPropertyDescriptor(own,'crossOrigin').get.call(document.body)}catch(error){wrong+=error instanceof TypeError}if(wrong!==1)throw 'receiver';");
}

#[test]
fn a_change_of_crossorigin_asks_again() {
    let mut page = opened("<img id=i src=/a>");
    run(&mut page, "document.getElementById('i').crossOrigin='anonymous';");
    let requests = page.2.take_image_changes().2;
    assert_eq!(requests.iter().map(|request| (request.source.as_str(), request.marks.cors == crate::http::CorsSettingsMode::NoCors)).collect::<Vec<_>>(), [("/a", false)]);
}

#[test]
fn a_file_that_the_page_has_already_takes_nothing_from_its_requests() {
    let mut page = opened("");
    run(&mut page, "var i=new Image;i.src='/a';");
    page.2.state.images.spend_attempts();
    for reused in [true, false] {
        for mut request in page.2.take_image_changes().2 { request.available = reused; assert!(page.2.settle_dynamic_image(&request, true)); }
        let (doc, forms, realm) = &mut page;
        let refused = realm.console_eval(doc, forms, "i.src='/b'").errors;
        assert_eq!(refused, usize::from(!reused), "{}", realm.report());
    }
}
