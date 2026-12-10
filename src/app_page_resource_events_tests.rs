use super::*;
use crate::{csp::PolicySet, image::Bitmap, loader::Script, scripting::Page};
use std::sync::Arc;

fn resource_document(markup: &str, source: &str) -> (App, PageDocument) {
    let mut app = App::new();
    app.location = navigation::address("https://resources.test/start", &Location::home()).unwrap();
    app.base_location = app.location.clone();
    let document = html::parse_loaded_document_with_scripting(markup, true, &|| Ok(())).unwrap();
    let sources = (0..document.nodes.len()).filter_map(|node|
        document.attr(node, "src").map(|source| (node, source.to_owned()))).collect();
    let mut doc = PageDocument::new(document);
    let mut page = Page::new();
    app.page_startup(None, sources, true).bind(&mut page, &doc.document, app.history.local().unwrap());
    let result = doc.turn().start_before_load(page, &[Script { node:0, label:"fixture".into(), source:source.into() }], &PolicySet::default());
    assert_eq!(result.errors, 0, "{}", doc.scripting.as_ref().unwrap().report());
    (app, doc)
}

fn bitmap(width: usize) -> Arc<Bitmap> {
    Arc::new(Bitmap { width, height: 1, pixels: vec![0xff332211; width] })
}

#[test]
fn parser_image_callbacks_retire_superseded_sources_before_window_load() {
    let (app, mut doc) = resource_document("<title>waiting</title><img id='first' src='/one'><img id='second' src='/two'>",
        "var first=document.getElementById('first'),second=document.getElementById('second');var calls='';first.onload=function(){calls+='a';second.src='/three';};second.onload=function(){calls+='b';};window.onload=function(){document.title=calls+'-load';};");
    let first = (0..doc.document.nodes.len()).find(|&n| doc.document.attr(n,"id")==Some("first")).unwrap();
    let second = (0..doc.document.nodes.len()).find(|&n| doc.document.attr(n,"id")==Some("second")).unwrap();
    let update = loader::ImageUpdate { images: HashMap::from([(first, bitmap(4)), (second, bitmap(9))]),
        animations: HashMap::new(), outcomes: vec![(first,true), (second,true)], events: Vec::new(), skipped: 0 };
    let ResourceResult::Images { current, .. } = ResourceCommand::Initial { update, budget: app.image_budget_snapshot(), dispatch_events: true }.deliver(&mut doc)
        else { panic!("parser images did not return") };
    assert_eq!(current.iter().map(|(node, _)| *node).collect::<Vec<_>>(), [first]);
    doc.turn().finish_loading();
    assert_eq!(doc.document.title, "waiting");
    let request = doc.scripting.as_mut().unwrap().take_image_changes().2.pop_front().unwrap();
    let asset = DecodedImage { bitmap: bitmap(7), animation: None, notice: None };
    let ResourceResult::Images { current, .. } = ResourceCommand::Image(request.clone(), Ok(asset), app.image_budget_snapshot()).deliver(&mut doc)
        else { panic!("replacement image did not return") };
    assert_eq!(current[0].0, second);
    assert_eq!(current[0].1.as_ref().unwrap().bitmap.width, 7);
    let page = doc.scripting.as_mut().unwrap();
    page.set_background_pending(false);
    page.finish_background_loading(&mut doc.document, &mut doc.forms);
    assert_eq!(doc.document.title, "ab-load", "{}", page.report());
    assert!(matches!(ResourceCommand::Image(request, Err("late".into()), app.image_budget_snapshot()).deliver(&mut doc), ResourceResult::Retired));
}

#[test]
fn parser_image_settlement_can_apply_pixels_without_author_callbacks() {
    let (app, mut doc) = resource_document(
        "<title>waiting</title><img id='photo' src='/one'>",
        "document.getElementById('photo').onload=()=>document.title='callback';",
    );
    let node = (0..doc.document.nodes.len())
        .find(|&node| doc.document.attr(node, "id") == Some("photo")).unwrap();
    let update = loader::ImageUpdate {
        images: HashMap::from([(node, bitmap(4))]), animations: HashMap::new(),
        outcomes: vec![(node, true)], events: Vec::new(), skipped: 0,
    };
    let command = ResourceCommand::Initial { update, budget: app.image_budget_snapshot(), dispatch_events: false };
    let ResourceResult::Images { current, parser: true, .. } = command.deliver(&mut doc) else {
        panic!("Parser image did not settle");
    };
    assert_eq!(current.len(), 1);
    assert_eq!(current[0].0, node);
    assert_eq!(current[0].1.as_ref().unwrap().bitmap.width, 4);
    assert_eq!(doc.document.title, "waiting");
}

#[test]
fn stylesheet_completion_keeps_current_final_base_and_updates_geometry_before_handler() {
    let (app, mut doc) = resource_document("<title>waiting</title><div id='box'>box</div>",
        "var link=document.createElement('link');link.rel='stylesheet';link.href='/initial.css';link.onload=function(){document.title='width-'+document.getElementById('box').clientWidth;};document.head.appendChild(link);");
    let request = doc.scripting.as_mut().unwrap().take_dynamic_stylesheets().pop_front().unwrap();
    let final_base = navigation::address("https://resources.test/redirected/final.css", &app.location).unwrap();
    let text = "#box { width: 73px }";
    let response = FetchedStylesheet::from_test_response(text.as_bytes(), final_base.clone());
    let ResourceResult::Stylesheet { source: Some((css, base)), .. } =
        ResourceCommand::Stylesheet(request, Ok(response), HashMap::new()).deliver(&mut doc)
        else { panic!("sheet was not applied") };
    assert_eq!(css, text);
    assert_eq!(base, final_base);
    assert_eq!(doc.document.title,"width-73","{}", doc.scripting.as_ref().unwrap().report());
}
