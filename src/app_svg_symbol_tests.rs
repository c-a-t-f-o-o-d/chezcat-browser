//! Icon sprites through the real App document, cascade and layout.
use super::*;

fn open(markup: &str) -> App {
    let mut app = App::new();
    app.resize(400, 300);
    app.document = crate::html::parse(markup);
    app.forms = Forms::new(&app.document);
    app.reflow();
    app
}
fn node(app: &App, name: &str) -> usize {
    (0..app.document.nodes.len()).find(|&n| app.document.attr(n, "id") == Some(name)).unwrap()
}
fn center(app: &App, name: &str) -> u32 {
    let image = app.images.get(&node(app, name)).unwrap_or_else(|| panic!("{name}: {}", app.status));
    image.pixels[image.height / 2 * image.width + image.width / 2]
}

const SPRITE: &str = "<svg id=sprite style='display:none'><symbol id=dot viewBox='0 0 24 24'><path d='M0 0H24V24H0Z'/></symbol>\
    <symbol id=line viewBox='0 0 24 24'><g fill=none stroke=currentColor stroke-width=24><path d='M0 12H24'/></g></symbol>\
    <symbol id=fixed viewBox='0 0 24 24'><rect width=24 height=24 fill='#123456'/></symbol>\
    <linearGradient id=paint><stop stop-color='#102030'/><stop offset=1 stop-color='#102030'/></linearGradient></svg>";

#[test]
fn svg_symbol_sprite_icons_resolve_across_islands_and_inherit_host_paint() {
    for (before, after) in [(SPRITE, ""), ("", SPRITE)] {
        let app = open(&format!(
            "<style>.a{{fill:#a01020}}.b{{color:#20a040}}</style><body>{before}\
             <svg id=a class=a width=24 height=24><use href='#dot'/></svg>\
             <svg id=b class=b width=24 height=24><use xlink:href='#line'/></svg>\
             <svg id=c class=a width=24 height=24><use href='#fixed'/></svg>\
             <svg id=d width=24 height=24><rect width=24 height=24 fill='url(#paint)'/></svg>{after}</body>"
        ));
        assert!(!app.status.starts_with("Inline SVG"), "{}", app.status);
        assert_eq!(center(&app, "a"), 0xffa01020);
        assert_eq!(center(&app, "b"), 0xff20a040);
        assert_eq!(center(&app, "c"), 0xff123456);
        assert_eq!(center(&app, "d"), 0xff102030);
    }
}

#[test]
fn svg_symbol_use_host_paint_wins_over_the_definition_ancestry() {
    let app = open(
        "<body><svg style='display:none' fill='#0000ff' color='#0000ff'><symbol id=plain><rect width=24 height=24 /></symbol>\
         <symbol id=current><rect width=24 height=24 fill=currentColor /></symbol>\
         <symbol id=reset><g fill='#00ff00'><rect width=24 height=24 style='fill:inherit'/></g></symbol></svg>\
         <svg id=a width=24 height=24><use href='#plain' fill='#a01020'/></svg>\
         <svg id=b width=24 height=24 color='#20a040'><use href='#current'/></svg>\
         <svg id=c width=24 height=24 fill='#a01020'><use href='#reset'/></svg></body>",
    );
    assert_eq!(center(&app, "a"), 0xffa01020, "{}", app.status);
    assert_eq!(center(&app, "b"), 0xff20a040, "{}", app.status);
    assert_eq!(center(&app, "c"), 0xff00ff00, "{}", app.status);
}

#[test]
fn svg_symbol_shared_definitions_keep_their_own_inherited_color() {
    // Paint servers inherit from their own ancestors, unlike use instances.
    let app = open(
        "<body><svg style='display:none' color='#204060'><g fill='#ff0000'><linearGradient id=ramp>\
         <stop stop-color=currentColor /></linearGradient></g></svg>\
         <svg id=a width=16 height=16 color='#a01020'><rect width=16 height=16 fill='url(#ramp)'/></svg></body>",
    );
    assert_eq!(center(&app, "a"), 0xff204060, "{}", app.status);
}

#[test]
fn svg_symbol_transitive_references_and_missing_targets() {
    let app = open(
        "<body><svg style='display:none'><symbol id=outer viewBox='0 0 8 8'><use href='#inner'/></symbol></svg>\
         <svg style='display:none'><g fill='#ff0000'><rect id=inner width=8 height=8 fill='url(#ramp)'/></g></svg>\
         <svg style='display:none'><linearGradient id=ramp href='#stops'/></svg>\
         <svg style='display:none'><linearGradient id=stops><stop stop-color='#304050'/></linearGradient></svg>\
         <div id=html></div><template><svg><rect id=inert width=8 height=8 /></svg></template>\
         <svg id=a width=16 height=16><use href='#outer'/></svg>\
         <svg id=b width=16 height=16><rect width=16 height=16 fill='#a01020'/><use href='#absent'/><use href='#html'/><use href='#inert'/></svg></body>",
    );
    assert_eq!(center(&app, "a"), 0xff304050, "{}", app.status);
    assert_eq!(center(&app, "b"), 0xffa01020, "{}", app.status);
}

#[test]
fn svg_symbol_source_changes_update_every_instance() {
    let mut app = open(&format!(
        "<body>{SPRITE}<svg id=a width=24 height=24><use href='#fixed'/></svg><svg id=b width=24 height=24><use href='#fixed'/></svg></body>"
    ));
    assert_eq!((center(&app, "a"), center(&app, "b")), (0xff123456, 0xff123456), "{}", app.status);
    let symbol = node(&app, "fixed");
    let shape = app.document.nodes[symbol].children[0];
    let crate::html::NodeKind::Element { attrs, .. } = &mut app.document.nodes[shape].kind else { panic!() };
    attrs.iter_mut().find(|a| a.name.html_is("fill")).unwrap().value = "#654321".into();
    app.reflow();
    assert_eq!((center(&app, "a"), center(&app, "b")), (0xff654321, 0xff654321), "{}", app.status);
    let crate::html::NodeKind::Element { attrs, .. } = &mut app.document.nodes[symbol].kind else { panic!() };
    attrs.iter_mut().find(|a| a.name.html_is("id")).unwrap().value = "renamed".into();
    app.reflow();
    assert_eq!((center(&app, "a"), center(&app, "b")), (0, 0), "{}", app.status);
}

#[test]
fn svg_symbol_island_ids_stay_preferred_and_shared_sprites_stay_bounded() {
    let app = open(&format!(
        "<body>{SPRITE}<svg id=a width=24 height=24><symbol id=fixed><rect width=24 height=24 fill='#a01020'/></symbol><use href='#fixed'/></svg>\
         <svg id=b width=24 height=24><use href='#fixed'/></svg></body>"
    ));
    assert_eq!(center(&app, "a"), 0xffa01020, "{}", app.status);
    assert_eq!(center(&app, "b"), 0xff123456, "{}", app.status);
    // Only the referenced definition is carried into another island.
    let source = &app.inline_svg_sources[&node(&app, "b")].content.text;
    assert!(source.contains("id=\"fixed\"") && !source.contains("id=\"dot\""), "{source}");
}
