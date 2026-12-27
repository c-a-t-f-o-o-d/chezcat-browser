use super::*;
use crate::csp::PolicySet;

const BASE: &str = "https://example.test/index";

/// A page of 600 by 400 pixels that shows `body`, with images on or off.
pub(in crate::scripting) fn opened(body: &str, images: bool, policy: &PolicySet) -> (Document, Forms, Page) {
    let mut doc = crate::html::parse(&format!("<!doctype html><body style='margin:0'>{body}</body>"));
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::for_test();
    page.set_location(&crate::navigation::address(BASE, &crate::navigation::Location::home()).unwrap());
    page.set_geometry(crate::script_geometry::Geometry::new(600, 400, 1.0, &HashMap::new(), HashMap::new(), &crate::fonts::Book::system()));
    page.set_initial_images(HashMap::new(), &HashMap::new(), false, images);
    let outcome = page.start_with_policy(&mut doc, &mut forms, &[], policy);
    assert_eq!(outcome.errors, 0, "{}", page.report());
    (doc, forms, page)
}

pub(in crate::scripting) fn eval(opened: &mut (Document, Forms, Page), source: &str) {
    let (doc, forms, page) = opened;
    let outcome = page.console_eval(doc, forms, source);
    assert_eq!(outcome.errors, 0, "{source}\n{}", page.report());
}

pub(in crate::scripting) fn asked(opened: &mut (Document, Forms, Page)) -> Vec<String> {
    opened.2.take_image_changes().2.into_iter().map(|request| request.source.rsplit('/').next().unwrap().to_owned()).collect()
}

/// What the page asks for once it has been laid out at this place.
pub(in crate::scripting) fn shown(opened: &mut (Document, Forms, Page), scroll: i32) -> Vec<String> {
    eval(opened, "document.body.getBoundingClientRect()");
    opened.2.set_geometry_scroll(scroll);
    let (doc, _, page) = opened;
    let any = page.reach_lazy_images(doc);
    let files = asked(opened);
    assert_eq!(any, !files.is_empty());
    files
}

#[test]
fn a_lazy_image_asks_near_the_view_or_when_it_becomes_eager() {
    let mut page = opened("<img id=near loading=lazy width=9 height=9 src=/near><img id=gone loading=lazy style='display:none' src=/gone>\
        <div style='height:3000px'></div><img id=far loading=' lazy' src=/spaced><img id=low loading=LAZY width=9 height=9 src=/low style='position:absolute;top:3000px'><img id=last loading=lazy width=9 height=9 src=/last>", true, &PolicySet::default());
    // Only the value itself is the keyword. The loader gets the other image.
    assert_eq!(asked(&mut page), Vec::<String>::new());
    eval(&mut page, "var d=document,g=function(i){return d.getElementById(i)};['near','gone','low','last'].forEach(function(i){if(g(i).complete||g(i).currentSrc!=='https://example.test/'+i)throw i+g(i).currentSrc})");
    assert_eq!(shown(&mut page, 0), ["near"]);
    assert_eq!(shown(&mut page, 0), Vec::<String>::new());
    eval(&mut page, "g('last').loading='eager'");
    assert_eq!(asked(&mut page), ["last"]);
    // One step before the distance, and at it.
    assert_eq!(shown(&mut page, 3000 - 400 - 1250 - 1), Vec::<String>::new());
    assert_eq!(shown(&mut page, 3000 - 400 - 1250), ["low"]);
    eval(&mut page, "g('gone').style.display='block'");
    assert_eq!(shown(&mut page, 0), ["gone"]);
}

#[test]
fn the_attribute_counts_as_it_is_when_the_script_ends() {
    let mut page = opened("<div style='height:3000px'></div><p id=end></p>", true, &PolicySet::default());
    eval(&mut page, "var d=document,end=d.getElementById('end'),make=function(){var i=d.createElement('img');i.width=i.height=9;end.append(i);return i},\
        a=make(),b=make(),c=make(),e=make(),f=make();\
        a.src='/a';a.loading='lazy';b.loading='lazy';b.src='/b';b.loading='eager';c.loading='lazy';c.src='';e.loading='lazy';e.src='/e';e.src='/e2';\
        var o=new Image;o.loading='lazy';o.src='/outside'");
    let mut files = asked(&mut page);
    files.sort();
    // An image without an address fails at once.
    assert_eq!(files, ["", "b"]);
    assert_eq!(shown(&mut page, 0), Vec::<String>::new());
    // The files of others that have asked already do not change by it.
    eval(&mut page, "b.loading='lazy'");
    assert_eq!(shown(&mut page, 2700), ["a", "e2"]);
    eval(&mut page, "d.body.prepend(o)");
    assert_eq!(shown(&mut page, 0), ["outside"]);
    // Outside of the document only the attribute ends the waiting.
    eval(&mut page, "var q=new Image;q.loading='lazy';q.src='/q'");
    assert_eq!(shown(&mut page, 0), Vec::<String>::new());
    eval(&mut page, "q.removeAttribute('loading')");
    let request = page.2.take_image_changes().2.pop_front().unwrap();
    assert!(request.outside && request.source.ends_with("/q"));
    // Every new file waits for its own turn.
    eval(&mut page, "a.src='/a2'");
    assert_eq!(asked(&mut page), Vec::<String>::new());
    assert_eq!(shown(&mut page, 0), Vec::<String>::new());
    assert_eq!(shown(&mut page, 2700), ["a2"]);
}

#[test]
fn an_image_without_a_size_is_where_its_neighbours_say() {
    let far = "<div style='height:3000px'></div>";
    for (body, now) in [
        (format!("<img loading=lazy src=/a>{far}"), true),
        (format!("{far}<img loading=lazy src=/a>"), false),
        (format!("{far}<p>text <b><i><img loading=lazy src=/a></i></b></p>"), false),
        (format!("{far}<img loading=lazy src=/a style='width:20px'>"), false),
        // These can be anywhere, so they do not wait.
        (format!("<div style='position:relative'>{far}<img loading=lazy src=/a style='position:absolute;top:0'></div>"), true),
        (format!("<div style='display:flex;flex-direction:column'>{far}<img loading=lazy src=/a style='order:-1'></div>"), true),
        // An element without a box does not come near.
        ("<div style='display:none'><img loading=lazy src=/a></div>".to_owned(), false),
    ] {
        let mut page = opened(&body, true, &PolicySet::default());
        assert_eq!(shown(&mut page, 0).len(), usize::from(now), "{body}");
        assert_eq!(shown(&mut page, 2700).len(), usize::from(!now && !body.contains("none")), "{body}");
    }
}

#[test]
fn a_waiting_image_does_not_hold_the_load_event_and_outlives_a_stop() {
    let mut page = opened("<div style='height:3000px'></div><img id=low loading=lazy width=9 height=9 src=/low>", true, &PolicySet::default());
    eval(&mut page, "if(document.readyState!=='complete')throw document.readyState");
    page.2.clear_image_requests();
    assert_eq!(shown(&mut page, 2700), ["low"]);
}

#[test]
fn images_wait_only_where_scripts_run_and_images_are_shown() {
    let mut sandbox = PolicySet::default();
    sandbox.add_header("sandbox allow-same-origin");
    assert!(!may_wait(true, true, &sandbox) && !may_wait(false, true, &PolicySet::default()) && !may_wait(true, false, &PolicySet::default()));
    let mut page = opened("<p id=end></p>", false, &PolicySet::default());
    eval(&mut page, "var i=new Image;i.loading='lazy';i.src='/off'");
    assert_eq!(asked(&mut page), ["off"]);
}

#[test]
fn a_page_with_thousands_of_lazy_images_asks_for_a_part_of_them() {
    // These have a place far from each other.
    let mut page = opened(&"<img loading=lazy src=/a style='display:block;width:20px;height:20px'>".repeat(6000), true, &PolicySet::default());
    assert_eq!(shown(&mut page, 0).len(), (400 + 1250) / 20 + 1);
    assert_eq!(shown(&mut page, 60_000).len(), (1250 + 400 + 1250) / 20 + 1);
    // And these are all at the same.
    let mut page = opened(&"<img loading=lazy src=/a style='position:absolute;top:0;width:1px;height:1px'>".repeat(5000), true, &PolicySet::default());
    eval(&mut page, "document.body.getBoundingClientRect()");
    let (doc, _, scripts) = (&page.0, &page.1, &mut page.2);
    assert!(scripts.reach_lazy_images(doc));
    let requests = scripts.take_image_changes().2;
    assert_eq!(requests.len(), TOGETHER);
    assert!(!scripts.reach_lazy_images(doc));
    scripts.state.changed = false;
    for request in requests.iter().take(2) { scripts.settle_dynamic_image(request, false); }
    assert!(std::mem::take(&mut scripts.state.changed));
    scripts.reach_lazy_images(doc);
    assert_eq!(scripts.take_image_changes().2.len(), 2);
}

#[test]
fn a_reached_limit_reports_itself_and_images_of_the_markup_do_not_count() {
    let mut page = opened("<img id=a loading=lazy width=9 height=9 src=/a>", true, &PolicySet::default());
    page.2.state.images.spend_attempts();
    assert_eq!(shown(&mut page, 0), ["a"]);
    eval(&mut page, "var a=document.getElementById('a');a.src='/b'");
    let errors = page.2.state.errors;
    assert_eq!(shown(&mut page, 0), Vec::<String>::new());
    assert_eq!(page.2.state.errors, errors + 1, "{}", page.2.report());
    eval(&mut page, "if(!a.complete)throw 'waits'");
}
