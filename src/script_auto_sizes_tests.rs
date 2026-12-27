use super::super::tests::{eval, opened, shown};
use super::super::*;
use crate::image_selection::Environment;

const FILES: &str = "srcset='/s 100w, /m 200w, /l 800w'";
const TOOLS: &str = "var g=function(i){return document.getElementById(i)},file=function(i){return g(i).currentSrc.replace('https://example.test/','')},\
    same=function(a,b,what){if(a!==b)throw what+': '+a+' is not '+b},size=function(i){var r=g(i).getBoundingClientRect();return r.width+'x'+r.height}";

fn page(body: &str) -> (Document, Forms, Page) {
    let mut page = opened(body, true, &crate::csp::PolicySet::default());
    eval(&mut page, TOOLS);
    page
}

#[test]
fn an_image_chooses_by_the_width_of_its_content() {
    let mut page = page(&format!("<img id=a loading=lazy sizes=auto width=100 {FILES}><img id=b loading=lazy sizes='AUTO, 150px' style='width:120px' {FILES}>\
        <img id=c loading=lazy sizes=auto style='box-sizing:border-box;width:120px;padding:0 6px;border:4px solid' {FILES}>\
        <img id=d loading=lazy sizes=' auto' width=9 {FILES}><img id=e loading=lazy sizes='99px,auto' width=700 {FILES}>\
        <picture><source media='(max-width:9px)' sizes=auto srcset='/no 1w'><source sizes='(min-width:9px) auto' srcset='/x 90w, /y 800w'><img id=f loading=lazy sizes='auto,1px' width=80 {FILES}></picture>\
        <picture><source sizes=auto srcset='/x 90w, /y 800w'><img id=h loading=lazy sizes=1px width=80 {FILES}></picture>\
        <img id=i sizes=auto width=9 {FILES}><img id=j loading=lazy sizes='auto,150px' style='display:none' {FILES}>"));
    // Nothing has a width before the page is laid out.
    eval(&mut page, "same(['a','b','c','d','e','f','h','j'].map(file).join(),'l,m,l,l,s,y,y,m','before')");
    let mut files = shown(&mut page, 0);
    files.sort();
    assert_eq!(files, ["l", "m", "s", "s", "s", "x", "y"]);
    eval(&mut page, "same(['a','b','c','d','e','f','h','j'].map(file).join(),'s,m,s,l,s,x,y,m','after')");
    eval(&mut page, "g('j').style.cssText='display:block;width:20px'");
    assert_eq!(shown(&mut page, 0), ["s"]);
}

#[test]
fn a_waiting_image_follows_its_width_and_one_with_a_file_only_when_it_grows() {
    let mut page = page(&format!("<div id=space style='height:9000px'></div><img id=a loading=lazy sizes=auto width=100 {FILES}>"));
    page.2.begin_pictures(Environment { viewport_width: 600.0, viewport_height: 400.0, density: 1.0 });
    for (width, file) in [(100, "s"), (300, "l"), (150, "m"), (90, "s")] {
        eval(&mut page, &format!("g('a').width={width}"));
        assert_eq!(shown(&mut page, 0), Vec::<String>::new());
        eval(&mut page, &format!("same(file('a'),'{file}','{width}')"));
    }
    eval(&mut page, "g('space').remove()");
    assert_eq!(shown(&mut page, 0), ["s"]);
    let mut at = |width: i32| {
        eval(&mut page, &format!("g('a').width={width}"));
        assert_eq!(shown(&mut page, 0), Vec::<String>::new());
        let asks = page.2.take_wider_images();
        (asks, page.2.picture_orders(&page.0).into_iter().map(|order| order.source.rsplit('/').next().unwrap().to_owned()).collect::<Vec<_>>())
    };
    assert_eq!(at(95), (false, vec![]));
    assert_eq!(at(20), (false, vec![]));
    assert_eq!(at(180), (true, vec!["m".into()]));
    assert_eq!(at(199), (false, vec!["m".into()]));
    // The order of a greater width replaces the one before it.
    assert_eq!(at(400), (true, vec!["l".into()]));
    assert_eq!(at(10), (false, vec!["l".into()]));
    // A new choice counts from the width as it is.
    eval(&mut page, "g('a').srcset='/t 50w, /u 900w'");
    assert_eq!(shown(&mut page, 0), ["t"]);
    // Without the attribute the width does not count.
    eval(&mut page, "g('a').loading='eager';g('a').width=300");
    assert_eq!(shown(&mut page, 0), Vec::<String>::new());
    assert!(!page.2.take_wider_images());
}

#[test]
fn a_hidden_image_keeps_its_last_width_until_it_leaves_the_document() {
    let mut page = page(&format!("<img id=a loading=lazy sizes=auto width=100 {FILES}>"));
    assert_eq!(shown(&mut page, 0), ["s"]);
    eval(&mut page, "g('a').style.display='none';g('a').srcset='/n 100w, /o 800w'");
    assert_eq!(shown(&mut page, 0), Vec::<String>::new());
    eval(&mut page, "same(file('a'),'n','the last width');var a=g('a');a.remove()");
    assert_eq!(shown(&mut page, 0), Vec::<String>::new());
    assert!(page.2.state.images.choices.widths.is_empty());
    eval(&mut page, "document.body.append(a);a.srcset='/p 95w, /q 800w';a.sizes='auto,90px'");
    assert_eq!(shown(&mut page, 0), Vec::<String>::new());
    eval(&mut page, "same(file('a'),'p','no width')");
    eval(&mut page, "a.style.display='';a.width=200");
    assert_eq!(shown(&mut page, 0), ["q"]);
}

#[test]
fn automatic_sizes_do_not_depend_on_the_file() {
    let mut page = page(&format!("<style>.b{{box-sizing:border-box;padding:10px 20px;border:1px solid}}</style>\
        <img id=a sizes=auto loading=lazy {FILES}><img id=b sizes=auto style='width:100px' {FILES}><img id=c sizes='auto,9px' style='height:50px' {FILES}>\
        <img id=d sizes=auto width=80 height=60 {FILES}><img id=e sizes=auto class=b {FILES}><img id=f sizes=auto style='max-width:200px;min-height:160px' {FILES}>\
        <img id=h sizes=auto style='position:absolute;top:0;left:0' {FILES}><div id=i style='display:inline-block'><img sizes=auto {FILES}></div>\
        <div style='display:flex'><img id=j sizes=auto {FILES}><img id=k sizes=auto style='height:40px' {FILES}></div><img id=l sizes=auto src=/l><img id=m sizes=9px src=/l>"));
    let sizes = "same(['a','b','c','d','e','f','h','j','k','l'].map(size).join(),'300x150,100x150,300x50,80x60,342x172,200x160,300x150,300x150,300x40,300x150','sizes');same(g('i').offsetWidth,300,'around')";
    eval(&mut page, sizes);
    for node in 0..page.0.nodes.len() {
        if tag(&page.0, node) == "img" { page.2.set_native_image_dimensions(node, Some((40, 10))); }
    }
    eval(&mut page, sizes);
    eval(&mut page, "same(size('m'),'40x10','without the keyword')");
}
