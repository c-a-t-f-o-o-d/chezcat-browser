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
    page.take_image_changes().2.into_iter().map(|request| (request.source, request.density, request.unmarked)).collect()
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
fn an_image_outside_of_the_document_chooses_when_it_enters() {
    let mut page = opened("<div id=box></div>");
    assert_eq!(asks(&mut page, "var i=new Image,p=document.createElement('picture'),s=document.createElement('source');i.srcset='/a 2x';p.append(s,i);s.srcset='/b 3x';"), []);
    assert_eq!(asks(&mut page, "document.getElementById('box').append(p);"), [("/b".to_owned(), 3.0, true)]);
    // Another place for the whole picture changes nothing.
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
