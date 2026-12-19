use super::*;

#[test]
fn top_level_location_exposes_stable_empty_readonly_ancestor_origins() {
    let mut doc = crate::html::parse("<!doctype html><html><head><title>Origins</title></head><body></body></html>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::for_test();
    let source = crate::navigation::address("https://video.example.test/watch?v=one", &crate::navigation::Location::home()).unwrap();
    page.set_location(&source);
    page.set_resource_base(&source);
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0, "{}", page.report());
    let result = page.console_eval(&mut doc, &mut forms, r#"
var origins=location.ancestorOrigins;
var copied=Array.from(origins);
if (typeof origins!=='object'||origins===null||origins!==location.ancestorOrigins
    || origins.length!==0||origins.item(0)!==null||origins.contains(location.origin)!==false
    || '0' in origins||!('ancestorOrigins' in location)||Object.keys(origins).length!==0
    || !Array.isArray(copied)||copied.length!==0)
    throw Error('top-level ancestor origins contract');
"#);
    assert_eq!(result.errors, 0, "{}", page.report());
}

#[test]
fn initial_blank_child_location_lists_parent_origin() {
    let mut doc = crate::html::parse("<!doctype html><html><head></head><body></body></html>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::for_test();
    let source = crate::navigation::address("https://video.example.test/watch", &crate::navigation::Location::home()).unwrap();
    page.set_location(&source);
    page.set_resource_base(&source);
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0, "{}", page.report());
    let result = page.console_eval(&mut doc, &mut forms, r#"
var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);
var list=frame.contentWindow.location.ancestorOrigins;
var copied=Array.from(list,function(origin,index){return origin+'#'+index;});
if (list!==frame.contentWindow.location.ancestorOrigins || list.length!==1
    || list[0]!==location.origin || list.item(0)!==location.origin
    || list.item(1)!==null || !list.contains(location.origin)
    || list.contains('https://other.example.test')
    || copied.length!==1 || copied[0]!==location.origin+'#0') throw Error('child ancestor origins contract');
"#);
    assert_eq!(result.errors, 0, "{}", page.report());
    let other = crate::navigation::address("https://other.example.test/", &crate::navigation::Location::home()).unwrap();
    page.set_location(&other);
    let blocked = page.console_eval(&mut doc, &mut forms, "Array.from(list);");
    assert_eq!(blocked.errors, 1, "{}", page.report());
    assert!(page.report().contains("Foreign Window access"), "{}", page.report());
}
