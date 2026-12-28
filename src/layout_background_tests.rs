use super::*;
use crate::html::parse;

fn node(doc: &Document, id: &str) -> usize {
    doc.nodes
        .iter()
        .enumerate()
        .find_map(|(index, _)| (doc.attr(index, "id") == Some(id)).then_some(index))
        .unwrap()
}

fn background(
    page: &Layout,
    node: usize,
) -> (
    usize,
    ClipRect,
    [i32; 4],
    crate::paint::BackgroundPresentation,
) {
    page.items
        .iter()
        .enumerate()
        .find_map(|(index, item)| match item {
            PaintItem::Background {
                node: owner,
                x,
                y,
                width,
                height,
                origin_insets,
                presentation,
                ..
            } if *owner == node => Some((
                index,
                ClipRect::new(*x, *y, *width, *height),
                *origin_insets,
                presentation.clone(),
            )),
            _ => None,
        })
        .unwrap()
}

fn border(page: &Layout, node: usize) -> ClipRect {
    let value = page.border_rects[node].as_ref().unwrap();
    ClipRect::new(value.x, value.y, value.width, value.height)
}

#[test]
fn background_has_final_block_height_and_paints_between_color_borders_and_content() {
    let doc = parse("<body style='margin:0'><div id=target style='width:60px;height:40px;padding:3px;border:2px solid blue;background-color:red;background-image:url(Pixels/Case.ppm)'>Text</div></body>");
    let page = build_viewport(&doc, 300, 200, 1.0, &HashMap::new(), &HashMap::new());
    let target = node(&doc, "target");
    let (index, rect, edges, _) = background(&page, target);
    assert_eq!(rect, ClipRect::new(0, 0, 70, 50));
    assert_eq!(rect, border(&page, target));
    assert_eq!(edges, [2; 4]);
    assert!(matches!(
        page.items[index - 1],
        PaintItem::Rect {
            color: 0xff0000,
            ..
        }
    ));
    assert!(page.items[index + 1..index + 5].iter().all(|item| matches!(
        item,
        PaintItem::Rect {
            color: 0x0000ff,
            ..
        }
    )));
    assert!(page.items[index + 5..]
        .iter()
        .any(|item| matches!(item, PaintItem::Text(_))));
    if let PaintItem::Background { image, .. } = &page.items[index] {
        assert_eq!(image.url, "Pixels/Case.ppm");
        assert_eq!(image.stylesheet, None);
    }
}

#[test]
fn background_does_not_change_intrinsic_layout_or_create_replaced_atoms() {
    let markup = "<body style='margin:0'><div style='display:flex;width:220px'><div id=target style='flex:1;min-width:0;padding:3px;BACKGROUND'>Original wrapping words</div><div style='width:40px'>B</div></div></body>";
    let plain = parse(&markup.replace("BACKGROUND", ""));
    let decorated = parse(&markup.replace("BACKGROUND", "background-image:url(HugeUndecoded.ppm)"));
    let a = layout(&plain, 300);
    let b = layout(&decorated, 300);
    assert_eq!(a.height, b.height);
    assert_eq!(
        border(&a, node(&plain, "target")),
        border(&b, node(&decorated, "target"))
    );
    assert_eq!(
        a.runs
            .iter()
            .map(|run| (&run.text, run.x, run.y, run.width(), run.height()))
            .collect::<Vec<_>>(),
        b.runs
            .iter()
            .map(|run| (&run.text, run.x, run.y, run.width(), run.height()))
            .collect::<Vec<_>>()
    );
    assert_eq!(a.controls.len(), b.controls.len());
    assert_eq!(a.targets, b.targets);
    assert!(!b
        .items
        .iter()
        .any(|item| matches!(item, PaintItem::Image { .. })));
}

#[test]
fn background_follows_flex_stretch_relative_offsets_and_resolved_zoom_positions() {
    let doc = parse("<body style='margin:0'><div style='display:flex;width:200px;height:100px'><div id=target style='flex:1;min-width:0;padding:2px;border:1px solid red;position:relative;left:5px;top:7px;background-image:url(Tile.ppm);background-position:right 2em bottom 1rem;background-size:contain;background-repeat:repeat-y'>A</div><div style='flex:1;min-width:0'>B</div></div></body>");
    let page = build_viewport(&doc, 600, 400, 2.0, &HashMap::new(), &HashMap::new());
    let target = node(&doc, "target");
    let (_, rect, edges, presentation) = background(&page, target);
    assert_eq!(rect, border(&page, target));
    assert_eq!(rect.bottom - rect.top, 200);
    assert_eq!((rect.left, rect.top), (10, 14));
    assert_eq!(edges, [2; 4]);
    assert_eq!(presentation.scale, 2.0);
    assert_eq!(presentation.size, css::BackgroundSize::Contain);
    assert_eq!(presentation.repeat, [false, true]);
    assert_eq!(presentation.position, [(1.0, -64.0), (1.0, -32.0)]);
}

#[test]
fn background_table_cell_stretch_keeps_decoration_out_of_valign_content_translation() {
    let doc = parse("<body style='margin:0'><table cellpadding=0 cellspacing=0 style='width:200px'><tr><td style='height:70px'>A</td><td id=cell valign=bottom style='padding:2px;border:1px solid blue;background-image:url(Cell.ppm)'><div id=child style='height:10px'>B</div></td></tr></table></body>");
    let page = layout(&doc, 400);
    let cell = node(&doc, "cell");
    let (_, rect, _, _) = background(&page, cell);
    assert_eq!(rect, border(&page, cell));
    assert_eq!(rect.bottom - rect.top, 70);
    assert_eq!(border(&page, node(&doc, "child")).bottom, rect.bottom - 3);
}

#[test]
fn background_uses_ancestor_clips_and_fixed_scroll_round_trips() {
    let doc = parse("<body style='margin:0'><div style='width:80px;height:40px;border:2px solid black;overflow:hidden'><div id=clipped style='width:100px;height:80px;position:relative;left:10px;top:5px;background-image:url(Clip.ppm)'></div><div id=fixed style='position:fixed;left:100px;top:20px;width:30px;height:20px;background-image:url(Fixed.ppm)'></div></div></body>");
    let mut page = build_viewport(&doc, 400, 200, 1.0, &HashMap::new(), &HashMap::new());
    let clipped = node(&doc, "clipped");
    let (index, rect, _, _) = background(&page, clipped);
    assert_eq!(rect, border(&page, clipped));
    assert_eq!(page.paint_clip(index), Some(ClipRect::new(2, 2, 80, 40)));
    let fixed = node(&doc, "fixed");
    let (index, start, _, _) = background(&page, fixed);
    assert_eq!(page.paint_clip(index), None);
    assert!(page.paint_is_positioned(index));
    page.set_scroll(123);
    assert_eq!(background(&page, fixed).1, start.translate_y(123));
    page.set_scroll(0);
    assert_eq!(background(&page, fixed).1, start);
}

#[test]
fn background_blocks_clickthrough_without_inventing_a_link_or_native_target() {
    let doc = parse("<body style='margin:0'><a href=behind><img id=media src=fixture.ppm width=100 height=60></a><div id=cover style='position:absolute;left:0;top:0;width:50px;height:30px;background-image:url(Cover.ppm)'></div></body>");
    let page = build_viewport(&doc, 300, 200, 1.0, &HashMap::new(), &HashMap::new());
    let media = node(&doc, "media");
    assert!(!page.image_topmost_at(media, 10, 10));
    assert!(page.image_topmost_at(media, 60, 10));
    assert_eq!(page.link_at(10, 10), None);
    assert_eq!(page.link_at(60, 10), Some("behind"));
    assert_eq!(page.control_at(10, 10), None);
    assert_eq!(page.targets, ["behind"]);
}

#[test]
fn background_reuses_inline_block_box_but_defers_inline_fragments_and_replaced_decorations() {
    let doc = parse("<body style='margin:0'><span id=inline style='background-image:url(Inline.ppm)'>A</span><span id=box style='display:inline-block;width:40px;height:20px;background-image:url(Box.ppm)'>B</span><img id=image src=fixture.ppm width=20 height=20 style='background-image:url(Replaced.ppm)'></body>");
    let page = layout(&doc, 300);
    let owners: Vec<_> = page
        .items
        .iter()
        .filter_map(|item| match item {
            PaintItem::Background { node, .. } => Some(*node),
            _ => None,
        })
        .collect();
    assert_eq!(owners, [node(&doc, "box")]);
    assert_eq!(
        background(&page, node(&doc, "box")).1,
        border(&page, node(&doc, "box"))
    );
}

#[test]
fn bitmap_and_backing_color_share_used_box_clip_without_changing_image_phase_or_hits() {
    for display in ["block","inline-block","flex","grid"] {
        for zoom in [1.0,2.0] {
            for (clip,expected) in [("border-box",[0;4]),("padding-box",[2;4]),("content-box",[5,7,9,13]),("text",[0;4])] {
                let doc=parse(&format!("<body style='margin:0'><a id=target href=next style='display:{display};width:60px;height:40px;padding:3px 5px 7px 11px;border:2px solid transparent;background-color:red;background-image:url(Tile.ppm);background-clip:{clip};background-position:right 2px bottom 3px;background-repeat:repeat-x;background-size:contain'></a></body>"));
                let page=build_viewport(&doc,400,300,zoom,&HashMap::new(),&HashMap::new());
                let target=node(&doc,"target");let (index,rect,edges,presentation)=background(&page,target);
                let insets=expected.map(|n|(n as f32*zoom) as i32);
                assert_eq!(rect,border(&page,target));
                assert_eq!((rect.right-rect.left,rect.bottom-rect.top),((80.0*zoom) as i32,(54.0*zoom) as i32));
                assert_eq!(edges,[(2.0*zoom) as i32;4]);
                match page.items[index] {PaintItem::Background {clip_insets,..}=>assert_eq!(clip_insets,insets),_=>unreachable!()}
                match page.items[index-1] {
                    PaintItem::RoundedRect {background_insets,radius,border,color,..}=>{
                        assert_eq!(background_insets,insets);assert_eq!(radius,0.0);assert!(border.is_none());assert_eq!(color,0xff0000);
                    }
                    PaintItem::Rect {color,..}=>{assert_eq!(insets,[0;4]);assert_eq!(color,0xff0000);}
                    _=>panic!("missing paired background color"),
                }
                assert_eq!(presentation.position,[(1.0,-2.0*zoom),(1.0,-3.0*zoom)]);
                assert_eq!(presentation.size,css::BackgroundSize::Contain);assert_eq!(presentation.repeat,[true,false]);
                // Transparent padding and border remain part of the link box.
                assert_eq!(page.link_node_at(rect.left+1,rect.top+1),Some(target));
                assert_eq!(page.link_node_at(rect.right,rect.top+1),None);
            }
        }
    }
}

#[test]
fn bitmap_clip_insets_survive_fixed_scroll_and_empty_content_geometry() {
    let doc=parse("<body style='margin:0'><a id=target href=next style='position:fixed;left:10px;top:20px;display:block;width:0;height:0;padding:3px 5px;border:2px solid red;background-color:blue;background-image:url(Tile.ppm);background-clip:content-box'></a></body>");
    let mut page=build_viewport(&doc,400,200,1.0,&HashMap::new(),&HashMap::new());let target=node(&doc,"target");
    let (index,start,edges,_)=background(&page,target);assert_eq!(edges,[2;4]);assert_eq!((start.right-start.left,start.bottom-start.top),(14,10));
    for scroll in [123,0] {
        page.set_scroll(scroll);let (_,rect,_,_)=background(&page,target);assert_eq!(rect,start.translate_y(scroll));
        match page.items[index] {PaintItem::Background {clip_insets,..}=>assert_eq!(clip_insets,[5,7,5,7]),_=>unreachable!()}
    }
}

#[test]
fn bitmap_background_origin_and_clip_use_independent_resolved_boxes_with_zoom() {
    for display in ["block","inline-block","flex","grid"] {for zoom in [1.0,2.0] {
        for(origin,want_origin)in [("border-box",[0;4]),("padding-box",[2;4]),("content-box",[5,7,9,13])] {
            for(clip,want_clip)in [("border-box",[0;4]),("padding-box",[2;4]),("content-box",[5,7,9,13])] {
                let doc=parse(&format!("<body style='margin:0'><a id=target href=next style='display:{display};width:60px;height:40px;padding:3px 5px 7px 11px;border:2px solid transparent;background-image:url(Tile.ppm);background-origin:{origin};background-clip:{clip};background-size:50% auto;background-position:right 2px bottom 3px;background-repeat:no-repeat'></a></body>"));
                let page=build_viewport(&doc,400,300,zoom,&HashMap::new(),&HashMap::new());let target=node(&doc,"target");let(index,rect,_,presentation)=background(&page,target);
                assert_eq!((rect.right-rect.left,rect.bottom-rect.top),((80.0*zoom) as i32,(54.0*zoom) as i32));
                match page.items[index] {PaintItem::Background {origin_insets,clip_insets,..}=>{assert_eq!(origin_insets,want_origin.map(|n|(n as f32*zoom)as i32));assert_eq!(clip_insets,want_clip.map(|n|(n as f32*zoom)as i32));},_=>unreachable!()}
                assert_eq!(presentation.position,[(1.0,-2.0*zoom),(1.0,-3.0*zoom)]);assert_eq!(presentation.repeat,[false;2]);
                assert_eq!(page.link_node_at(rect.left+1,rect.top+1),Some(target));
            }
        }
    }}
}
#[test]
fn bitmap_background_origin_fixed_empty_content_and_default_preserve_geometry() {
    for(origin,expected)in [("content-box",[5,7,5,7]),("padding-box",[2;4]),("border-box",[0;4])] {
        let doc=parse(&format!("<body style='margin:0'><a id=target href=next style='position:fixed;left:10px;top:20px;display:block;width:0;height:0;padding:3px 5px;border:2px solid red;background-image:url(Tile.ppm);background-origin:{origin}'></a></body>"));
        let mut page=build_viewport(&doc,400,200,1.0,&HashMap::new(),&HashMap::new());let target=node(&doc,"target");let(index,start,_,_)=background(&page,target);
        for scroll in [123,0] {page.set_scroll(scroll);let(_,rect,_,_)=background(&page,target);assert_eq!(rect,start.translate_y(scroll));match page.items[index]{PaintItem::Background{origin_insets,..}=>assert_eq!(origin_insets,expected),_=>unreachable!()}}
    }
}

#[test]
fn bitmap_radius_retains_outer_value_through_zoom_final_size_and_scroll() {
    for display in ["block","flex","grid","inline-block"] {for zoom in [1.0,2.0] {
        for (clip,inset) in [("border-box",0),("padding-box",4),("content-box",12)] {
            let doc=parse(&format!("<body style='margin:0'><a id=target href=next style='display:{display};width:60px;height:24px;padding:8px;border:4px solid transparent;border-radius:1000px;background-image:url(Tile.ppm);background-origin:content-box;background-clip:{clip}'></a></body>"));
            let mut page=build_viewport(&doc,400,300,zoom,&HashMap::new(),&HashMap::new());let target=node(&doc,"target");
            let(index,start,_,_)=background(&page,target);
            match page.items[index] {PaintItem::Background{radius,clip_insets,origin_insets,..}=>{
                assert_eq!(radius,1000.0*zoom,"keep authored radius until final sizing");
                assert_eq!(clip_insets,[(inset as f32*zoom) as i32;4]);assert_eq!(origin_insets,[(12.0*zoom)as i32;4]);
            },_=>unreachable!()}
            for scroll in [33,0] {page.set_scroll(scroll);let(_,rect,_,_)=background(&page,target);
                assert_eq!(rect,start); // Ordinary box coordinates do not change with viewport scroll.
                match page.items[index] {PaintItem::Background{radius,..}=>assert_eq!(radius,1000.0*zoom),_=>unreachable!()}
            }
            assert_eq!(page.link_node_at(20,20),Some(target));
        }
    }}
}

#[test]
fn bitmap_radius_preserves_unsupported_border_and_inner_curve_fallbacks() {
    for extra in ["border-color:red","padding:2px 8px;background-clip:content-box","border-radius:50%","border-top-left-radius:2px"] {
        let doc=parse(&format!("<body style='margin:0'><div id=target style='width:60px;height:24px;padding:8px;border:4px solid transparent;border-radius:12px;background-image:url(Tile.ppm);{extra}'></div></body>"));
        let page=layout(&doc,400);let(index,_,_,_)=background(&page,node(&doc,"target"));
        match page.items[index] {PaintItem::Background{radius,..}=>assert_eq!(radius,0.0,"{extra}"),_=>unreachable!()}
    }
    let doc=parse("<body style='margin:0'><div style='display:flex;height:80px'><div id=target style='width:50px;border-radius:1000px;background-image:url(Tile.ppm)'></div></div></body>");
    let page=layout(&doc,400);let(index,rect,_,_)=background(&page,node(&doc,"target"));
    assert_eq!(rect.bottom-rect.top,80,"flex stretch updates final image geometry");
    match page.items[index] {PaintItem::Background{radius,..}=>assert_eq!(radius,1000.0),_=>unreachable!()}
}

#[test]
fn colored_bitmap_material_moves_only_to_admitted_circular_image_item() {
    for zoom in [1.0,2.0] {for clip in ["border-box","padding-box","content-box"] {
        let doc=parse(&format!("<body style='margin:0'><a id=target href=next style='position:fixed;left:10px;top:20px;display:block;width:60px;height:24px;padding:8px;border:4px solid transparent;border-radius:1000px;background-color:blue;background-image:url(Tile.ppm);background-clip:{clip}'></a></body>"));
        let mut page=build_viewport(&doc,400,300,zoom,&HashMap::new(),&HashMap::new());let target=node(&doc,"target");
        let(index,start,_,_)=background(&page,target);
        match page.items[index] {PaintItem::Background{radius,backing_color,..}=>{
            assert_eq!(radius,1000.0*zoom);assert_eq!(backing_color,Some(0x0000ff));
        },_=>unreachable!()}
        match page.items[index-1]{PaintItem::Rect{alpha,..}|PaintItem::RoundedRect{alpha,..}=>assert_eq!(alpha,0),_=>panic!("missing original geometry")}
        for scroll in [33,0]{page.set_scroll(scroll);assert_eq!(background(&page,target).1,start.translate_y(scroll));}
    }}
    for extra in ["background-image:none","border-color:red","border-radius:50%","padding:2px 8px;background-clip:content-box"] {
        let doc=parse(&format!("<body style='margin:0'><div id=target style='width:60px;height:24px;padding:8px;border:4px solid transparent;border-radius:12px;background-color:blue;background-image:url(Tile.ppm);{extra}'></div></body>"));
        let page=layout(&doc,400);let target=node(&doc,"target");
        let colors:Vec<_>=page.items.iter().filter_map(|item|match item{
            PaintItem::Rect{node,color,alpha,..}|PaintItem::RoundedRect{node,color,alpha,..} if *node==target&&*color==0x0000ff=>Some(*alpha),_=>None}).collect();
        assert!(colors.contains(&255),"unsupported or absent image keeps its color: {extra}");
        for item in &page.items{if let PaintItem::Background{node,backing_color,..}=item{if *node==target{assert_eq!(*backing_color,None);}}}
    }
}
