use super::*;

fn page(markup: &str, rules: &str, width: i32, zoom: f32) -> (Document, Layout) {
    let doc = crate::html::parse(&format!("<html><head><style>html,body{{margin:0;padding:0}}{rules}</style></head><body>{markup}</body></html>"));
    let layout = build_viewport(&doc, width, 480, zoom, &HashMap::new(), &HashMap::new());
    (doc, layout)
}
fn node(doc: &Document, id: &str) -> usize { (0..doc.nodes.len()).find(|&n| doc.attr(n, "id") == Some(id)).unwrap() }
fn rect(doc: &Document, layout: &Layout, id: &str) -> [i32; 4] {
    let r = layout.border_rects[node(doc, id)].unwrap(); [r.x, r.y, r.width, r.height]
}
const FOUR: &str = "<div id=g><div id=a></div><div id=b></div><div id=c></div><div id=d></div></div><div id=after></div>";

#[test]
fn explicit_grid_fixed_fraction_columns_share_row_heights_and_gaps() {
    let (doc, layout) = page(FOUR, "#g{display:grid;width:330px;grid-template-columns:100px 1fr;gap:10px 30px}#a{height:20px}#b{height:40px}#c{height:10px}#d{height:30px}#after{height:1px}", 640, 1.0);
    for (id, expected) in [("g",[0,0,330,80]),("a",[0,0,100,20]),("b",[130,0,200,40]),("c",[0,50,100,10]),("d",[130,50,200,30]),("after",[0,80,640,1])] {
        assert_eq!(rect(&doc,&layout,id),expected,"{id}");
    }
}

#[test]
fn explicit_grid_fraction_ratios_base_floors_and_partial_fractions() {
    for (columns, expected) in [("1fr 2fr",[100,200]),("minmax(160px,1fr) 2fr",[160,140]),("0.25fr 0.25fr",[75,75]),("minmax(80px,0fr) 1fr",[80,220]),("minmax(100px,50px) 1fr",[100,200])] {
        let (doc, layout) = page("<div id=g><div id=a></div><div id=b></div></div>",&format!("#g{{display:grid;width:300px;grid-template-columns:{columns}}}#a,#b{{height:20px;min-width:0}}"),640,1.0);
        assert_eq!([rect(&doc,&layout,"a")[2],rect(&doc,&layout,"b")[2]],expected,"{columns}");
        assert_eq!(rect(&doc,&layout,"b")[0],expected[0],"{columns}");
    }
}

#[test]
fn explicit_grid_percentage_repeat_and_fraction_rounding_use_container_width() {
    let (doc,layout)=page(FOUR,"#g{display:grid;width:402px;grid-template-columns:25% repeat(3,1fr);column-gap:10px}#g div{height:10px;min-width:0}",640,1.0);
    assert_eq!(rect(&doc,&layout,"a"),[0,0,101,10]);
    assert_eq!(rect(&doc,&layout,"b"),[111,0,90,10]);
    assert_eq!(rect(&doc,&layout,"c"),[211,0,91,10]);
    assert_eq!(rect(&doc,&layout,"d"),[312,0,90,10]);
}

#[test]
fn explicit_grid_auto_minimum_respects_scrollable_and_zero_minimum_items() {
    for (rule, expected) in [("",[200,100]),("min-width:0",[150,150]),("overflow:hidden",[150,150])] {
        let (doc,layout)=page("<div id=g><div id=a><div id=wide></div></div><div id=b></div></div>",&format!("#g{{display:grid;width:300px;grid-template-columns:1fr 1fr}}#wide{{width:200px;height:10px}}#a{{{rule}}}#b{{height:10px}}"),640,1.0);
        assert_eq!([rect(&doc,&layout,"a")[2],rect(&doc,&layout,"b")[2]],expected,"{rule}");
    }
}

#[test]
fn explicit_grid_auto_tracks_stretch_normally_but_start_keeps_content_widths() {
    for (justify, expected) in [("",[100,200]),("justify-content:normal",[100,200]),("justify-content:start",[50,150])] {
        let (doc,layout)=page("<div id=g><div id=a><div id=aa></div></div><div id=b><div id=bb></div></div>",&format!("#g{{display:grid;width:300px;grid-template-columns:auto auto;{justify}}}#aa{{width:50px;height:10px}}#bb{{width:150px;height:10px}}"),640,1.0);
        assert_eq!([rect(&doc,&layout,"a")[2],rect(&doc,&layout,"b")[2]],expected,"{justify}");
    }
}

#[test]
fn explicit_grid_height_stretches_rows_once_and_preserves_item_alignment() {
    let (doc,layout)=page(FOUR,"#g{display:grid;width:200px;height:110px;grid-template-columns:1fr 1fr;row-gap:10px}#b{height:20px;align-self:end}#d{height:10px;align-self:center}",640,1.0);
    assert_eq!(rect(&doc,&layout,"a"),[0,0,100,55]);
    assert_eq!(rect(&doc,&layout,"b"),[100,35,100,20]);
    assert_eq!(rect(&doc,&layout,"c"),[0,65,100,45]);
    assert_eq!(rect(&doc,&layout,"d"),[100,82,100,10]);
}

#[test]
fn explicit_grid_intrinsic_columns_contribute_to_flex_item_width() {
    let (doc,layout)=page("<div id=row><div id=g><div id=a></div><div id=b></div></div><div id=next></div></div>","#row{display:flex;width:400px}#g{display:grid;flex:none;grid-template-columns:80px 120px;gap:10px}#g div{height:20px}#next{width:10px;height:10px;flex:none}",640,1.0);
    assert_eq!(rect(&doc,&layout,"g")[2],210);
    assert_eq!(rect(&doc,&layout,"a"),[0,0,80,20]);
    assert_eq!(rect(&doc,&layout,"b"),[90,0,120,20]);
    assert_eq!(rect(&doc,&layout,"next")[0],210);
}

#[test]
fn explicit_grid_order_hidden_and_positioned_items_keep_automatic_cell_sequence() {
    let (doc,layout)=page("<div id=g><div id=a></div><div id=hidden></div><div id=overlay></div><div id=b></div><div id=c></div></div>","#g{display:grid;position:relative;width:200px;grid-template-columns:1fr 1fr;gap:10px}#g div{height:10px}#a{order:2}#c{order:-1}#hidden{display:none}#overlay{position:absolute;left:20px;top:20px;width:10px}",640,1.0);
    assert_eq!(rect(&doc,&layout,"c"),[0,0,95,10]);
    assert_eq!(rect(&doc,&layout,"b"),[105,0,95,10]);
    assert_eq!(rect(&doc,&layout,"a"),[0,20,95,10]);
    assert!(layout.border_rects[node(&doc,"hidden")].is_none());
    assert_eq!(rect(&doc,&layout,"overlay"),[20,20,10,10]);
}

#[test]
fn explicit_grid_nested_columns_and_anonymous_text_follow_actual_track_origins() {
    let (doc,layout)=page("<div id=g>Words<div id=nested><div id=a></div><div id=b></div></div><div id=c></div></div>","#g{display:grid;width:310px;grid-template-columns:100px 1fr;gap:10px;line-height:20px}#nested{display:grid;grid-template-columns:1fr 3fr}#a,#b,#c{height:10px}",640,1.0);
    assert_eq!(rect(&doc,&layout,"nested"),[110,0,200,20]);
    assert_eq!(rect(&doc,&layout,"a"),[110,0,50,10]);
    assert_eq!(rect(&doc,&layout,"b"),[160,0,150,10]);
    assert_eq!(rect(&doc,&layout,"c"),[0,30,100,10]);
    let text=layout.runs.iter().find(|r|r.text=="Words").unwrap();assert!(text.x<100);
}

#[test]
fn explicit_grid_link_hits_and_native_controls_move_with_columns_at_zoom() {
    for zoom in [1,2] {
        let (doc,layout)=page("<div id=g><a id=a href=first>First</a><input id=field style='width:70px;height:20px'><a id=b href=second>Second</a></div>","#g{display:grid;width:240px;grid-template-columns:100px 1fr;gap:10px}a{height:20px;background:#2468ac}",640,zoom as f32);
        assert_eq!(rect(&doc,&layout,"a"),[0,0,100*zoom,20*zoom]);
        assert_eq!(rect(&doc,&layout,"b"),[0,30*zoom,100*zoom,20*zoom]);
        assert_eq!(layout.link_at(50*zoom,10*zoom),Some("first"));
        assert_eq!(layout.link_at(50*zoom,40*zoom),Some("second"));
        assert_eq!(layout.link_at(105*zoom,10*zoom),None);
        let control=layout.controls.iter().find(|c|c.node==node(&doc,"field")).unwrap();assert_eq!(control.x,110*zoom);
    }
}

#[test]
fn explicit_grid_zero_width_track_keeps_zero_geometry() {
    let (doc,layout)=page("<div id=g><div id=a></div><div id=b></div></div>","#g{display:grid;width:100px;grid-template-columns:0px 1fr}#g div{height:10px}",640,1.0);
    assert_eq!(rect(&doc,&layout,"a"),[0,0,0,10]);
    assert_eq!(rect(&doc,&layout,"b"),[0,0,100,10]);
}

#[test]
fn explicit_grid_fixed_maximum_clamps_auto_minimum_but_preserves_author_minimum() {
    for (rule, first) in [("",100),("min-width:140px",140)] {
        let (doc,layout)=page("<div id=g><div id=a><div id=wide></div></div><div id=b></div></div>",&format!("#g{{display:grid;width:300px;grid-template-columns:minmax(auto,100px) 1fr}}#wide{{width:240px;height:10px}}#a{{{rule}}}#b{{height:10px}}"),640,1.0);
        assert_eq!(rect(&doc,&layout,"a"),[0,0,first,10],"{rule}");
        assert_eq!(rect(&doc,&layout,"b"),[first,0,300-first,10],"{rule}");
    }
}

#[test]
fn explicit_grid_intrinsic_auto_minimum_uses_fixed_limit_and_author_floor() {
    for (rule, first) in [("",100),("min-width:140px",140)] {
        let (doc,layout)=page("<div id=row><div id=g><div id=a><div id=wide></div></div><div id=b></div></div><div id=next></div></div>",&format!("#row{{display:flex;width:400px}}#g{{display:grid;flex:none;grid-template-columns:minmax(auto,100px) 80px;gap:10px}}#wide{{width:240px;height:10px}}#a{{{rule}}}#b,#next{{height:10px}}#next{{width:10px;flex:none}}"),640,1.0);
        assert_eq!(rect(&doc,&layout,"g")[2],first+90,"{rule}");
        assert_eq!(rect(&doc,&layout,"a")[2],first,"{rule}");
        assert_eq!(rect(&doc,&layout,"next")[0],first+90,"{rule}");
    }
}

#[test]
fn explicit_grid_block_contributions_keep_flex_percent_and_positioned_cases_separate() {
    for (parent, child, first, child_width) in [
        ("", "width:200px", 200, 200),
        ("display:flex", "width:200px", 150, 150),
        ("", "width:200%", 150, 300),
        ("", "width:200px;position:absolute", 150, 200),
    ] {
        let (doc,layout)=page("<div id=g><div id=a><div id=wide></div></div><div id=b></div></div>",&format!("#g{{display:grid;width:300px;grid-template-columns:1fr 1fr}}#a{{{parent}}}#wide{{{child};height:10px}}#b{{height:10px}}"),640,1.0);
        assert_eq!(rect(&doc,&layout,"a")[2],first,"{parent}; {child}");
        assert_eq!(rect(&doc,&layout,"b")[2],300-first,"{parent}; {child}");
        assert_eq!(rect(&doc,&layout,"wide")[2],child_width,"{parent}; {child}");
    }
}

#[test]
fn explicit_grid_variable_span_preserves_room_for_padded_headings() {
    let markup = "<div id=g><div id=hero><div id=inner><h1 id=heading>Wide heading</h1></div></div></div>";
    let rules = "@layer base{*{box-sizing:border-box}}\
        #g{display:grid;grid-template-columns:repeat(12,minmax(0,1fr));--wide:12}\
        #hero{grid-column:auto / span var(--wide);min-width:0;display:flex;flex-direction:column}\
        #inner{padding-inline:60px}#heading{margin:0;font-size:32px}";
    for width in [480, 1280] {
        let (doc, layout) = page(markup, rules, width, 1.0);
        assert_eq!(rect(&doc, &layout, "hero")[2], width);
        let heading = rect(&doc, &layout, "heading");
        assert_eq!((heading[0], heading[2]), (60, width - 120));
        assert!(heading[3] > 0 && heading[3] < 120);
    }
}

#[test]
fn explicit_grid_spans_include_gaps_and_advance_the_row_cursor() {
    let rules = "#g{display:grid;width:430px;grid-template-columns:repeat(4,1fr);gap:6px 10px}\
        #g div{height:20px;min-width:0}#a{grid-column:span 2}#b{grid-column:3 / -1}\
        #c{grid-column-start:2;grid-column-end:span 2}#d{grid-column:span 2}";
    let (doc, layout) = page(FOUR, rules, 600, 1.0);
    for (id, expected) in [
        ("a",[0,0,210,20]), ("b",[220,0,210,20]),
        ("c",[110,26,210,20]), ("d",[0,52,210,20]),
    ] {
        assert_eq!(rect(&doc, &layout, id), expected, "{id}");
    }
    assert_eq!(rect(&doc, &layout, "after")[1], 72);
}

#[test]
fn explicit_grid_line_pairs_keep_invalid_declarations_atomic() {
    let rules = "#g{display:grid;grid-template-columns:repeat(4,100px)}#g div{height:16px}\
        #a{grid-column:1/-1;grid-column:2/span 0}#b{grid-column:span 2 / 3}\
        #c{grid-column:span 2;grid-column:var(--missing)}#d{grid-column:span 999999999}";
    let (doc, layout) = page(FOUR, rules, 600, 1.0);
    assert_eq!(rect(&doc, &layout, "a"), [0,0,400,16]);
    assert_eq!(rect(&doc, &layout, "b"), [0,16,200,16]);
    assert_eq!(rect(&doc, &layout, "c"), [200,16,100,16]);
    assert_eq!(rect(&doc, &layout, "d"), [300,16,100,16]);
}
