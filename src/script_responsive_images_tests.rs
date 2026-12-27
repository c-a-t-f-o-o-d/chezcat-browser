use super::*;

fn opened(body: &str) -> (Document, Forms, Page) {
    let mut doc = crate::html::parse(&format!("<!doctype html><body>{body}</body>"));
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::for_test();
    page.set_location(&crate::navigation::address("https://example.test/index", &crate::navigation::Location::home()).unwrap());
    let outcome = page.start(&mut doc, &mut forms, &[]);
    assert_eq!(outcome.errors, 0, "{}", page.report());
    (doc, forms, page)
}

/// What a script asks for, as the file, its density and whether it is without CORS.
fn asks(opened: &mut (Document, Forms, Page), source: &str) -> Vec<(String, f64, bool)> {
    let (doc, forms, page) = opened;
    let outcome = page.console_eval(doc, forms, source);
    assert_eq!(outcome.errors, 0, "{source}\n{}", page.report());
    page.take_image_changes().2.into_iter().map(|request| (request.source, request.density, request.marks.cors == crate::http::CorsSettingsMode::NoCors)).collect()
}

#[test]
fn a_file_is_chosen_once_for_all_changes_of_a_script() {
    let mut page = opened("<picture id=p><source id=s srcset='/a 2x'><img id=i src=/plain></picture>");
    let get = "var d=document,p=d.getElementById('p'),s=d.getElementById('s'),i=d.getElementById('i');";
    assert_eq!(asks(&mut page, get), []);
    for (source, expected) in [
        ("s.srcset='/b 3x';s.sizes='1px';s.srcset='/c 4x';i.src='/new';", vec![("/c".to_owned(), 4.0, true)]),
        ("i.setAttribute('alt','text');s.id='t';p.title='title';", vec![]),
        ("i.setAttribute('crossorigin','');", vec![("/c".to_owned(), 4.0, false)]),
        ("s.removeAttribute('srcset');", vec![("/new".to_owned(), 1.0, false)]),
        ("d.body.innerHTML='<picture><source srcset=\"/x 2x\"><img src=/y></picture><img src=/z>';", vec![("/z".to_owned(), 1.0, true), ("/x".to_owned(), 2.0, true)]),
    ] {
        assert_eq!(asks(&mut page, source), expected, "{source}");
    }
}

#[test]
fn an_image_outside_of_the_document_chooses_before_it_enters() {
    let mut page = opened("<div id=box></div>");
    assert_eq!(asks(&mut page, "var i=new Image,p=document.createElement('picture'),s=document.createElement('source');i.srcset='/a 2x';p.append(s,i);s.srcset='/b 3x';"), [("/b".to_owned(), 3.0, true)]);
    // To enter or to change the place with the whole picture changes nothing.
    assert_eq!(asks(&mut page, "document.getElementById('box').append(p);"), []);
    assert_eq!(asks(&mut page, "document.body.prepend(p);"), []);
    assert_eq!(asks(&mut page, "document.body.prepend(i);"), [("/a".to_owned(), 2.0, true)]);
}

#[test]
fn the_properties_show_the_attributes_as_they_are() {
    let (mut doc, mut forms, mut page) = opened("<picture><source id=s srcset=' a ' media=print><img id=i sizes=1px></picture><p id=p>");
    let outcome = page.console_eval(&mut doc, &mut forms, "var get=function(id){return document.getElementById(id)},s=get('s'),i=get('i'),p=get('p');\
        var seen=[s.srcset,s.sizes,s.media,s.type,i.srcset,i.sizes].join('|');s.type='image/x';s.sizes=5;i.srcset=null;p.srcset='own';\
        seen+='|'+[s.getAttribute('type'),s.getAttribute('sizes'),i.getAttribute('srcset'),p.getAttribute('srcset'),'srcset' in i,'media' in s,'media' in i].join('|');\
        if(seen!==' a ||print|||1px|image/x|5|null||true|true|false')throw seen;");
    assert_eq!(outcome.errors, 0, "{}", page.report());
}

#[test]
fn a_reached_limit_reports_itself_and_leaves_the_shown_file() {
    let mut page = opened("<img id=i src=/plain>");
    assert_eq!(asks(&mut page, "var i=document.getElementById('i');i.srcset='/a 2x';").len(), 1);
    page.2.state.images.spend_attempts();
    let (doc, forms, realm) = &mut page;
    let outcome = realm.console_eval(doc, forms, "i.srcset='/b 2x';");
    assert_eq!(outcome.errors, 1);
    assert!(realm.report().contains("Dynamic image attempt limit reached"), "{}", realm.report());
    assert!(realm.take_image_changes().2.is_empty());
}

/// The files that images outside of the document ask for, and inside of it.
fn asked(page: &mut (Document, Forms, Page), source: &str) -> (Vec<String>, Vec<String>) {
    let (doc, forms, realm) = page;
    let outcome = realm.console_eval(doc, forms, source);
    assert_eq!(outcome.errors, 0, "{source}: {}", realm.report());
    let (outside, inside): (Vec<_>, Vec<_>) = realm.take_image_changes().2.into_iter().partition(|request| request.outside);
    (outside.into_iter().map(|request| request.source).collect(), inside.into_iter().map(|request| request.source).collect())
}

#[test]
fn every_image_whose_document_has_a_window_asks_for_its_file() {
    let mut page = opened("<div id=box></div><img id=i src=/i alt=x>");
    for (source, outside, inside) in [
        ("var a=new Image;a.src='/a';a.src='/b';", &["/b"][..], &[][..]),
        ("document.body.append(a);", &[], &[]),
        ("var b=document.createElement('img');b.setAttribute('src','/c');document.body.append(b);", &[], &["/c"]),
        ("var c=document.getElementById('i').cloneNode();", &["/i"], &[]),
        ("var d=document.createElement('div');d.innerHTML='<p><img src=/d><img alt=none></p><picture><source srcset=/e><img src=/f></picture>';", &["/d", "/e"], &[]),
        ("d.firstChild.firstChild.removeAttribute('src');", &[], &[]),
        ("c.src='';", &[""], &[]),
        // The content of a template, and other documents, have no window.
        ("var t=document.createElement('template');t.innerHTML='<img src=/never>';", &[], &[]),
        ("var other=document.implementation.createHTMLDocument('');var f=other.createElement('img');f.src='/never';other.body.append(f);", &[], &[]),
        ("new DOMParser().parseFromString('<img src=/never>','text/html');", &[], &[]),
    ] {
        let (now_outside, now_inside) = asked(&mut page, source);
        assert_eq!((now_outside.iter().map(String::as_str).collect::<Vec<_>>(), now_inside.iter().map(String::as_str).collect::<Vec<_>>()), (outside.to_vec(), inside.to_vec()), "{source}");
    }
}

#[test]
fn an_image_takes_its_file_into_the_document_without_another_event() {
    let mut page = opened("<div id=box></div>");
    let (doc, forms, realm) = &mut page;
    let run = |doc: &mut Document, forms: &mut Forms, realm: &mut Page, source: &str| assert_eq!(realm.console_eval(doc, forms, source).errors, 0, "{source}: {}", realm.report());
    run(doc, forms, realm, "var seen='',a=new Image;a.onload=function(){seen+=' load '+a.naturalWidth+'x'+a.width+a.complete};a.onerror=function(){seen+=' error'};a.srcset='/a 2x';");
    let request = realm.take_image_changes().2.pop_front().unwrap();
    assert!(request.outside && realm.settle_dynamic_image(&request, true));
    realm.hold_image_outside(request.node, Some((40, 20)));
    realm.finish_image_event(doc, forms, request.node, true);
    run(doc, forms, realm, "if(seen!==' load 40x40true'||!a.currentSrc.endsWith('/a'))throw seen+a.currentSrc;document.body.append(a);if(!a.complete||a.naturalWidth!==40)throw 'still there';");
    let entering = realm.take_image_changes().2.pop_front().unwrap();
    assert_eq!((entering.source.ends_with("/a"), entering.density, entering.outside), (true, 2.0, false));
    assert!(realm.current_image_request(&entering) && !realm.current_image_request(&request));
    // Scripts have heard of this file.
    assert!(!realm.settle_dynamic_image(&entering, true) && !realm.holds_image_outside(entering.node));
    // A change on the way leaves nothing of the earlier file.
    run(doc, forms, realm, "a.remove();a.src='/b';a.srcset='';");
    let next = realm.take_image_changes().2.pop_front().unwrap();
    assert!(next.outside && next.source == "/b" && !realm.current_image_request(&entering));
}

#[test]
fn an_attribute_that_means_the_same_asks_for_no_file() {
    let mut page = opened("<img id=i srcset='/a 1x' crossorigin=nonsense referrerpolicy=no-referrer>");
    assert_eq!(asks(&mut page, "var i=document.getElementById('i');"), []);
    let again = |cors: bool| vec![("/a".to_owned(), 1.0, !cors)];
    for (source, expected) in [
        ("i.setAttribute('crossorigin','');", vec![]),
        ("i.crossOrigin='anonymous';i.setAttribute('crossorigin','other');", vec![]),
        ("i.crossOrigin='use-credentials';", again(true)),
        ("i.setAttribute('crossorigin','USE-credentials');", vec![]),
        ("i.removeAttribute('crossorigin');", again(false)),
        ("i.setAttribute('referrerpolicy','No-Referrer');", vec![]),
        ("i.referrerPolicy='origin';", again(false)),
        ("i.referrerPolicy='';", again(false)),
        ("i.referrerPolicy='nonsense';i.removeAttribute('referrerpolicy');", vec![]),
        ("i.setAttribute('srcset','/a 1x');", again(false)),
        ("i.fetchPriority='high';", vec![]),
    ] {
        assert_eq!(asks(&mut page, source), expected, "{source}");
    }
}

#[test]
fn a_request_has_the_priority_that_the_image_has_after_the_script() {
    use crate::http::image_request::Priority;
    let mut opened = opened("<img id=i src=/i><img id=l loading=lazy src=/l><div id=d></div>");
    let mut asked = |source: &str| {
        let (doc, forms, page) = &mut opened;
        let outcome = page.console_eval(doc, forms, source);
        assert_eq!(outcome.errors, 0, "{source}\n{}", page.report());
        page.take_image_changes().2.into_iter().map(|request| (request.source, request.marks.priority)).collect::<Vec<_>>()
    };
    let get = "var get=function(id){return document.getElementById(id)};";
    for (source, name, expected) in [
        ("get('i').src='/a';get('i').fetchPriority='high';", "/a", Priority::High),
        ("get('i').fetchPriority='low';get('i').src='/b';", "/b", Priority::Low),
        ("get('i').src='/c';get('i').removeAttribute('fetchpriority');", "/c", Priority::Auto),
        ("var n=new Image;n.src='/d';n.setAttribute('fetchpriority','HIGH');", "/d", Priority::High),
        ("get('d').innerHTML='<img fetchpriority=low src=/e>';", "/e", Priority::Low),
        ("get('d').innerHTML='<picture><source srcset=/f><img fetchpriority=high src=/g></picture>';", "/f", Priority::High),
    ] {
        assert_eq!(asked(&format!("{get}{source}")), [(name.to_owned(), expected)], "{source}");
    }
}
