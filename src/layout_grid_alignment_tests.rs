//! Physical LTR grid inline alignment over the actual layout, paint and hit records.
use super::*;
use crate::paint::Canvas;

fn page(markup: &str, rules: &str) -> (Document, Layout) {
    let doc = crate::html::parse(&format!(
        "<html><head><style>html,body{{margin:0;padding:0}}{rules}</style></head><body>{markup}</body></html>"
    ));
    let layout = build_viewport(&doc, 640, 480, 1.0, &HashMap::new(), &HashMap::new());
    (doc, layout)
}

fn node(doc: &Document, id: &str) -> usize {
    (0..doc.nodes.len())
        .find(|&n| doc.attr(n, "id") == Some(id))
        .expect(id)
}

fn rect(doc: &Document, layout: &Layout, id: &str) -> [i32; 4] {
    let r = layout.border_rects[node(doc, id)].expect(id);
    [r.x, r.y, r.width, r.height]
}

#[test]
fn grid_inline_alignment_action_stack_positions_paint_and_real_hit_bounds() {
    let markup="<div id=actions><a id=first href='first'>Open</a><a id=middle href='middle'>Hold</a><a id=last href='last'>Send</a><a id=auto href='auto'>Close</a><a id=full href='full'>Review</a></div>";
    let rules="#actions{display:grid;position:absolute;left:16px;top:20px;width:192px;gap:8px;justify-items:end}
               a{display:inline-block;width:64px;height:32px;background:#2468ac}
               #first{justify-self:start}#middle{justify-self:center}#last{justify-self:end}#full{width:100%}";
    let (doc, layout) = page(markup, rules);
    assert_eq!(rect(&doc, &layout, "actions"), [16, 20, 192, 192]);
    let mut canvas = Canvas::new(240, 224);
    canvas.fill_rect(0, 0, 240, 224, 0xffffff);
    for (index, item) in layout.items.iter().enumerate() {
        if let PaintItem::Rect {
            x,
            y,
            width,
            height,
            color,
            alpha, .. } = item
        {
            canvas.set_clip(layout.paint_clip(index));
            canvas.fill_rect_alpha(*x, *y, *width, *height, *color, *alpha);
        }
    }
    for (row, (id, left, width)) in [
        ("first", 16, 64),
        ("middle", 80, 64),
        ("last", 144, 64),
        ("auto", 144, 64),
        ("full", 16, 192),
    ]
    .into_iter()
    .enumerate()
    {
        let top = 20 + 40 * row as i32;
        assert_eq!(rect(&doc, &layout, id), [left, top, width, 32], "{id}");
        let glyph = layout
            .runs
            .iter()
            .find(|run| {
                run.link
                    .is_some_and(|index| layout.link_targets().nth(index) == Some(id))
            })
            .expect(id);
        assert!(
            glyph.x >= left && glyph.x + glyph.width() <= left + width,
            "{id} text did not follow its box"
        );
        for x in 15..=208 {
            let inside = (left..left + width).contains(&x);
            assert_eq!(
                canvas.pixels[(top as usize + 29) * canvas.width + x as usize],
                if inside { 0x2468ac } else { 0xffffff },
                "{id} pixel {x}"
            );
            assert_eq!(
                layout.link_at(x, top + 29),
                inside.then_some(id),
                "{id} hit {x}"
            );
        }
        assert!(layout.link_at(left + 1, top + 33).is_none());
    }
}

#[test]
fn grid_inline_alignment_auto_width_fits_content_and_respects_edges_constraints_and_percentages() {
    let markup="<div id=grid><div class=fit id=center><div class=inner></div></div><div class=fit id=capped><div class=inner></div></div><div class=fit id=minimum><div class=inner></div></div><div class=fit id=stretch><div class=inner></div></div><div id=percent></div></div>";
    let rules="#grid{display:grid;width:200px;justify-items:center}
               .fit{padding:0 6px;border:2px solid black;margin-left:10px;margin-right:6px}.inner{width:54px;height:12px}
               #capped{justify-self:end;max-width:40px}#minimum{justify-self:end;min-width:80px}
               #stretch{justify-self:stretch}#percent{width:50%;height:4px}";
    let (doc, layout) = page(markup, rules);
    for (id, x, width) in [
        ("center", 67, 70),
        ("capped", 138, 56),
        ("minimum", 98, 96),
        ("stretch", 10, 184),
        ("percent", 50, 100),
    ] {
        let r = rect(&doc, &layout, id);
        assert_eq!((r[0], r[2]), (x, width), "{id}");
    }
    let child = doc.nodes[node(&doc, "center")].children[0];
    let inner = layout.border_rects[child].unwrap();
    assert_eq!(
        (inner.x, inner.width),
        (75, 54),
        "fit-content child's position and used width"
    );
}

#[test]
fn grid_inline_alignment_auto_margins_take_precedence_and_physical_margins_define_alignment_area() {
    let markup="<div id=grid><div id=leftauto></div><div id=rightauto></div><div id=both></div><div id=middle></div><div id=end></div></div>";
    let rules = "#grid{display:grid;width:200px;justify-items:end}#grid div{width:40px;height:6px}
               #leftauto{margin:0 10px 0 auto;justify-self:start}#rightauto{margin:0 auto 0 8px}
               #both{margin:0 auto;justify-self:start}#middle,#end{margin:0 20px 0 10px}
               #middle{justify-self:center}";
    let (doc, layout) = page(markup, rules);
    for (id, x) in [
        ("leftauto", 150),
        ("rightauto", 8),
        ("both", 80),
        ("middle", 75),
        ("end", 140),
    ] {
        let r = rect(&doc, &layout, id);
        assert_eq!((r[0], r[2]), (x, 40), "{id}");
    }
}

#[test]
fn grid_inline_alignment_shifted_overflow_clip_and_native_descendant_hit_match_their_boxes() {
    let markup="<div id=grid><div id=clip><a href='inside'>Go</a></div><div id=visible><a href='outside'>Go</a></div><div id=panel><input id=field value=kept></div></div>";
    let rules="#grid{display:grid;width:120px;justify-items:end;row-gap:3px}
               #clip,#visible{width:40px;height:16px}#clip{overflow:hidden}#visible{overflow:visible}
               a{display:block;width:80px;height:16px;background:#2468ac}#panel{width:48px}#field{width:24px}";
    let (doc, layout) = page(markup, rules);
    assert_eq!(rect(&doc, &layout, "clip"), [80, 0, 40, 16]);
    assert_eq!(rect(&doc, &layout, "visible"), [80, 19, 40, 16]);
    assert_eq!(layout.link_at(100, 8), Some("inside"));
    assert_eq!(layout.link_at(140, 8), None);
    assert_eq!(layout.link_at(140, 27), Some("outside"));
    let field = node(&doc, "field");
    let native = layout.controls.iter().find(|c| c.node == field).unwrap();
    assert_eq!(native.x, 72);
    assert_eq!(layout.control_at(native.x + 2, native.y + 2), Some(field));
    assert_eq!(layout.control_at(2, native.y + 2), None);
}

#[test]
fn grid_inline_alignment_does_not_reposition_ordinary_block_or_flex_items() {
    let markup = "<div id=plain><div id=block></div></div><div id=flex><div id=item></div></div>";
    let rules="#plain,#flex{width:180px;justify-items:end}#block,#item{width:48px;height:12px;justify-self:center}
               #flex{display:flex;flex-direction:column;align-items:start}";
    let (doc, layout) = page(markup, rules);
    assert_eq!(rect(&doc, &layout, "block"), [0, 0, 48, 12]);
    assert_eq!(rect(&doc, &layout, "item"), [0, 12, 48, 12]);
}

#[test]
fn grid_inline_alignment_nested_grid_uses_its_own_default_for_direct_items() {
    let markup="<div id=outer><div id=inner><div id=local></div></div><div id=other><div id=chosen></div><div id=override></div></div></div>";
    let rules =
        "#outer{display:grid;width:180px;justify-items:end}#inner,#other{display:grid;width:100px}
               #other{justify-items:center}#local,#chosen,#override{width:36px;height:7px}
               #chosen{justify-self:auto}#override{justify-self:end;justify-self:potato}";
    let (doc, layout) = page(markup, rules);
    assert_eq!(rect(&doc, &layout, "inner"), [80, 0, 100, 7]);
    assert_eq!(rect(&doc, &layout, "local"), [80, 0, 36, 7]);
    assert_eq!(rect(&doc, &layout, "other"), [80, 7, 100, 14]);
    assert_eq!(rect(&doc, &layout, "chosen"), [112, 7, 36, 7]);
    assert_eq!(rect(&doc, &layout, "override"), [144, 14, 36, 7]);
}

#[test]
fn grid_inline_alignment_substitution_and_rollback_follow_the_item_cascade() {
    let markup = "<div id=grid><div id=literal></div><div id=variable></div><div id=missing></div><div id=rollback style='justify-self:revert-layer'></div></div>";
    let rules = "#grid{display:grid;width:160px;--side:center;justify-items:end}
        #grid div{width:40px;height:12px}
        #literal{justify-self:start;justify-self:bogus}
        #variable{justify-self:var(--side)}
        #missing{justify-self:start;justify-self:var(--absent)}
        #rollback{justify-self:center}";
    let (doc, layout) = page(markup, rules);
    for (id, x) in [("literal", 0), ("variable", 60), ("missing", 120), ("rollback", 60)] {
        assert_eq!(rect(&doc, &layout, id)[0], x, "{id}");
    }
}

#[test]
fn grid_physical_inline_container_right_original_witness() {
 let(d,p)=page("<div id=grid><div id=a>a</div></div>","#grid{display:grid;width:100px;grid-template-columns:100px;justify-items:right}#a{width:20px;height:20px}");assert_eq!(rect(&d,&p,"a"),[80,0,20,20]);
}
#[test]
fn grid_physical_inline_self_right_original_witness() {
 let(d,p)=page("<div id=grid><div id=a>a</div></div>","#grid{display:grid;width:100px;grid-template-columns:100px;justify-items:start}#a{width:20px;height:20px;justify-self:right}");assert_eq!(rect(&d,&p,"a"),[80,0,20,20]);
}

#[test]
fn grid_physical_inline_explicit_margin_boxes_fit_overflow_constraints_and_zoom(){
 for zoom in[1.0,2.0]{for value in["left","right"]{for size in[20,140]{let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}#grid{{display:grid;width:100px;grid-template-columns:100px;justify-items:{value}}}#a{{width:{size}px;height:20px;padding:3px;border:2px solid blue;margin-left:5px;margin-right:7px}}</style><div id=grid><div id=a>a</div></div>"));let p=build_viewport(&d,640,480,zoom,&HashMap::new(),&HashMap::new());let b=rect(&d,&p,"a");let expected=if value=="left"{5}else{100-size-10-7};assert_eq!((b[0],b[2]),(expected*zoom as i32,(size+10)*zoom as i32),"{value}/{size}/{zoom}");}}}
 for value in["left","right"]{let(d,p)=page("<div id=grid><div id=a>a</div></div>",&format!("#grid{{display:grid;width:100px;grid-template-columns:100px;justify-items:{value}}}#a{{width:20px;min-width:40px;padding:3px;border:2px solid blue;margin-left:5px;margin-right:7px}}"));let b=rect(&d,&p,"a");assert_eq!((b[0],b[2]),(if value=="left"{5}else{43},50));}
}
#[test]
fn grid_physical_inline_auto_margin_priority_over_physical_alignment(){
 for value in["left","right"]{for(margin,x)in[("margin-left:auto",80),("margin-right:auto",0),("margin-left:auto;margin-right:auto",40)]{let(d,p)=page("<div id=grid><div id=a>a</div></div>",&format!("#grid{{display:grid;width:100px;grid-template-columns:100px;justify-items:{value}}}#a{{width:20px;height:20px;{margin}}}"));assert_eq!(rect(&d,&p,"a")[0],x);}}
}
#[test]
fn grid_physical_inline_auto_intrinsic_and_anonymous_widths_use_physical_edges(){
 for(value,reference)in[("left","start"),("right","end")]{
  let markup="<div id=grid><div id=a>Ao</div></div>";let rules=|v:&str|format!("#grid{{display:grid;width:100px;grid-template-columns:100px;justify-items:{v}}}#a{{padding:2px;border:1px solid blue}}");let(d,p)=page(markup,&rules(value));let(rd,rp)=page(markup,&rules(reference));assert_eq!(rect(&d,&p,"a"),rect(&rd,&rp,"a"));assert!(rect(&d,&p,"a")[2]<100&&rect(&d,&p,"a")[2]>6);
  let(_,p)=page("<div id=grid>Ao</div>",&format!("#grid{{display:grid;width:100px;grid-template-columns:100px;justify-items:{value}}}"));let(_,rp)=page("<div id=grid>Ao</div>",&format!("#grid{{display:grid;width:100px;grid-template-columns:100px;justify-items:{reference}}}"));assert_eq!(p.runs.len(),1);assert_eq!(p.runs.iter().map(|r|(r.x,r.y,r.width())).collect::<Vec<_>>(),rp.runs.iter().map(|r|(r.x,r.y,r.width())).collect::<Vec<_>>());assert_eq!(p.runs[0].x,if value=="left"{0}else{100-p.runs[0].width()});
 }
}
#[test]
fn grid_physical_inline_fixed_tracks_native_font_links_and_replaced_controls(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for zoom in[1.0,2.0]{for value in["left","right"]{let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;line-height:20px}}#grid{{display:grid;width:110px;grid-template-columns:40px 60px;gap:10px;justify-items:{value}}}#a{{width:30px;height:20px}}#field{{width:20px}}</style><div id=grid><a id=a href=physical-grid>Ao</a><input id=field value=kept></div>"));let p=build_viewport_with_fonts(&d,640,480,zoom,&HashMap::new(),&HashMap::new(),None,&fonts);let b=rect(&d,&p,"a");assert_eq!(b[0],if value=="left"{0}else{10*zoom as i32});let run=p.runs.iter().find(|r|r.link.is_some()).unwrap();assert_eq!(p.link_at(run.x+1,run.y+1),Some("physical-grid"));let n=node(&d,"field");let control=p.controls.iter().find(|c|c.node==n).unwrap();assert_eq!(p.control_at(control.x+1,control.y+1),Some(n));}}
}
#[test]
fn grid_physical_inline_does_not_reposition_existing_block_or_flex_consumers(){
 for value in["left","right"]{let(d,p)=page("<div id=plain><div id=block></div></div><div id=flex><div id=item></div></div>",&format!("#plain,#flex{{width:180px;justify-items:{value}}}#block,#item{{width:48px;height:12px;justify-self:{value}}}#flex{{display:flex;flex-direction:column;align-items:start}}"));assert_eq!(rect(&d,&p,"block"),[0,0,48,12]);assert_eq!(rect(&d,&p,"item"),[0,12,48,12]);}
}

#[test]
fn grid_overflow_mode_fitting_safe_center_original_witness(){
 let(d,p)=page("<div id=grid><div id=a>a</div></div>","#grid{display:grid;width:100px;grid-template-columns:100px;justify-items:safe center}#a{width:20px;height:20px}");assert_eq!(rect(&d,&p,"a"),[40,0,20,20]);
}
#[test]
fn grid_overflow_mode_unsafe_self_overflow_original_witness(){
 let(d,p)=page("<div id=grid><div id=a>a</div></div>","#grid{display:grid;width:100px;grid-template-columns:100px;justify-items:start}#a{width:140px;height:20px;justify-self:unsafe center}");assert_eq!(rect(&d,&p,"a"),[-20,0,140,20]);
}
#[test]
fn grid_overflow_mode_bare_end_auto_margin_original_witness(){
 let(d,p)=page("<div id=grid><div id=a>a</div></div>","#grid{display:grid;width:100px;grid-template-columns:100px;justify-items:end}#a{width:140px;height:20px;margin-left:auto}");assert_eq!(rect(&d,&p,"a"),[-40,0,140,20]);
}


#[test]
fn grid_overflow_mode_fit_overflow_margin_box_constraints_and_zoom(){
 for zoom in [1.0,2.0] {for property in ["justify-items","justify-self"] {for mode in ["safe","unsafe"] {for position in ["start","center","end","left","right"] {for size in [20,78,130] {
  let decl=format!("{property}:{mode} {position}");let container=if property=="justify-items"{decl.as_str()}else{"justify-items:start"};let item=if property=="justify-self"{decl.as_str()}else{""};
  let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}#grid{{display:grid;width:100px;grid-template-columns:100px;{container}}}#a{{width:{size}px;height:20px;padding:3px;border:2px solid blue;margin-left:5px;margin-right:7px;{item}}}</style><div id=grid><div id=a>a</div></div>"));let p=build_viewport(&d,640,480,zoom,&HashMap::new(),&HashMap::new());let spare=100-size-22;let offset=if mode=="safe"&&spare<0{0}else{match position{"center"=>(f64::from(spare)/2.0).round()as i32,"end"|"right"=>spare,_=>0}};assert_eq!(rect(&d,&p,"a")[0],(5+offset)*zoom as i32,"{decl}/{size}/{zoom}");
 }}}}}
 let(d,p)=page("<div id=grid><div id=a>a</div></div>","#grid{display:grid;width:100px;grid-template-columns:100px;justify-items:safe right}#a{width:20px;min-width:140px;height:20px}");assert_eq!(rect(&d,&p,"a"),[0,0,140,20]);
}
#[test]
fn grid_overflow_mode_auto_margins_absorb_fit_but_align_overflow(){
 for mode in ["safe","unsafe"] {for size in [20,140] {for(margins,fit_x)in[("margin-left:auto",80),("margin-right:auto",0),("margin-left:auto;margin-right:auto",40)] {
  let(d,p)=page("<div id=grid><div id=a>a</div></div>",&format!("#grid{{display:grid;width:100px;grid-template-columns:100px;justify-items:{mode} right}}#a{{width:{size}px;height:20px;{margins}}}"));assert_eq!(rect(&d,&p,"a")[0],if size==20{fit_x}else if mode=="safe"{0}else{-40},"{mode}/{size}/{margins}");
 }}}
}
#[test]
fn grid_overflow_mode_prefixed_normal_retains_normal_auto_sizing(){
 for mode in ["safe","unsafe"] {for item in ["<div id=a>Ao</div>","<input id=a value=Ao>"] {
  let markup=format!("<div id=grid>{item}</div>");let rules=|v:&str|format!("#grid{{display:grid;width:100px;grid-template-columns:100px}}#a{{justify-self:{v};padding:2px;border:1px solid blue}}");let(d,p)=page(&markup,&rules(&format!("{mode} normal")));let(rd,rp)=page(&markup,&rules("normal"));assert_eq!(rect(&d,&p,"a"),rect(&rd,&rp,"a"),"{mode}/{item}");
 }}
}
#[test]
fn grid_overflow_mode_anonymous_fit_and_unbreakable_overflow(){
 for text in ["Ao","AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"] {for mode in ["safe","unsafe"] {for position in ["center","right"] {
  let(_,p)=page(&format!("<div id=grid>{text}</div>"),&format!("#grid{{display:grid;width:100px;grid-template-columns:100px;justify-items:{mode} {position}}}"));assert_eq!(p.runs.len(),1);let run=&p.runs[0];let spare=100-run.width();assert_eq!(run.x,if mode=="safe"&&spare<0{0}else if position=="center"{(f64::from(spare)/2.0).round()as i32}else{spare});assert!(if text=="Ao"{spare>0}else{spare<0});
 }}}
}
#[test]
fn grid_overflow_mode_native_font_link_and_control_hit_movement(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
 for mode in ["safe","unsafe"] {for zoom in [1.0,2.0] {let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;line-height:20px}}#grid{{position:absolute;left:100px;display:grid;width:100px;grid-template-columns:100px;justify-items:{mode} right}}#a{{width:140px;height:20px}}#field{{width:140px}}</style><div id=grid><a id=a href=overflow-grid>Ao</a><input id=field value=kept></div>"));let p=build_viewport_with_fonts(&d,640,480,zoom,&HashMap::new(),&HashMap::new(),None,&fonts);assert_eq!(rect(&d,&p,"a")[0],if mode=="safe"{100}else{60}*zoom as i32);let run=p.runs.iter().find(|r|r.link.is_some()).unwrap();assert_eq!(p.link_at(run.x+1,run.y+1),Some("overflow-grid"));let n=node(&d,"field");let c=p.controls.iter().find(|c|c.node==n).unwrap();assert_eq!(p.control_at(c.x+1,c.y+1),Some(n));}}
}
#[test]
fn grid_overflow_mode_fixed_tracks_and_non_grid_controls(){
 for mode in ["safe","unsafe"] {let(d,p)=page("<div id=grid><div id=a>a</div><div id=b>b</div></div><div id=plain><div id=block></div></div><div id=flex><div id=item></div></div>",&format!("#grid{{display:grid;width:110px;grid-template-columns:40px 60px;gap:10px;justify-items:{mode} right}}#a{{width:60px;height:20px}}#b{{width:20px;height:20px}}#plain,#flex{{width:180px;justify-items:{mode} right}}#block,#item{{width:48px;height:12px;justify-self:{mode} right}}#flex{{display:flex;align-items:start}}"));assert_eq!(rect(&d,&p,"a")[0],if mode=="safe"{0}else{-20});assert_eq!(rect(&d,&p,"b")[0],90);assert_eq!(rect(&d,&p,"block")[0],0);assert_eq!(rect(&d,&p,"item")[0],0);}
}

#[test]
fn grid_flow_position_container_flex_end_original_witness(){
 let(d,p)=page("<div id=grid><div id=a>a</div></div>","#grid{display:grid;width:100px;grid-template-columns:100px;justify-items:flex-end}#a{width:20px;height:20px}");assert_eq!(rect(&d,&p,"a"),[80,0,20,20]);
}
#[test]
fn grid_flow_position_self_end_override_original_witness(){
 let(d,p)=page("<div id=grid><div id=a>a</div></div>","#grid{display:grid;width:100px;grid-template-columns:100px;justify-items:start}#a{width:20px;height:20px;justify-self:self-end}");assert_eq!(rect(&d,&p,"a"),[80,0,20,20]);
}
#[test]
fn grid_flow_position_explicit_unsafe_self_end_original_witness(){
 let(d,p)=page("<div id=grid><div id=a>a</div></div>","#grid{display:grid;width:100px;grid-template-columns:100px;justify-items:start}#a{width:140px;height:20px;justify-self:unsafe self-end}");assert_eq!(rect(&d,&p,"a"),[-40,0,140,20]);
}


#[test]
fn grid_flow_position_margin_box_fit_overflow_modes_and_zoom(){
 for zoom in [1.0,2.0]{for property in ["justify-items","justify-self"]{for mode in ["","safe ","unsafe "]{for position in ["self-start","self-end","flex-start","flex-end"]{for size in [20,78,130]{let decl=format!("{property}:{mode}{position}");let container=if property=="justify-items"{decl.as_str()}else{"justify-items:start"};let item=if property=="justify-self"{decl.as_str()}else{""};let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}#grid{{display:grid;width:100px;grid-template-columns:100px;flex-direction:row-reverse;{container}}}#a{{width:{size}px;height:20px;padding:3px;border:2px solid blue;margin-left:5px;margin-right:7px;{item}}}</style><div id=grid><div id=a>a</div></div>"));let p=build_viewport(&d,640,480,zoom,&HashMap::new(),&HashMap::new());let spare=100-size-22;let offset=if position.ends_with("end")&&!(mode=="safe "&&spare<0){spare}else{0};assert_eq!(rect(&d,&p,"a")[0],(5+offset)*zoom as i32,"{decl}/{size}/{zoom}");}}}}}
}
#[test]
fn grid_flow_position_auto_intrinsic_and_anonymous_sizing_uses_all_bases(){
 for position in ["self-start","self-end","flex-start","flex-end"]{for mode in ["","safe ","unsafe "]{let value=format!("{mode}{position}");let reference=if position.ends_with("end"){"end"}else{"start"};let markup="<div id=grid><div id=a>Ao</div></div>";let rules=|v:&str|format!("#grid{{display:grid;width:100px;grid-template-columns:100px;justify-items:{v}}}#a{{padding:2px;border:1px solid blue}}");let(d,p)=page(markup,&rules(&value));let(rd,rp)=page(markup,&rules(reference));assert_eq!(rect(&d,&p,"a"),rect(&rd,&rp,"a"));let width=rect(&d,&p,"a")[2];assert!(width>6&&width<100);
  for text in ["Ao","AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"]{let(_,p)=page(&format!("<div id=grid>{text}</div>"),&format!("#grid{{display:grid;width:100px;grid-template-columns:100px;justify-items:{value}}}"));assert_eq!(p.runs.len(),1);let run=&p.runs[0];let spare=100-run.width();assert_eq!(run.x,if position.ends_with("end")&&!(mode=="safe "&&spare<0){spare}else{0});assert!(if text=="Ao"{spare>0}else{spare<0});}
 }}
}
#[test]
fn grid_flow_position_auto_margin_and_constraint_paths(){
 for position in ["self-end","flex-end"]{for mode in ["","safe ","unsafe "]{for size in [20,140]{for(margin,fit)in[("margin-left:auto",80),("margin-right:auto",0),("margin-left:auto;margin-right:auto",40)]{let(d,p)=page("<div id=grid><div id=a>a</div></div>",&format!("#grid{{display:grid;width:100px;grid-template-columns:100px;justify-items:{mode}{position}}}#a{{width:{size}px;height:20px;{margin}}}"));assert_eq!(rect(&d,&p,"a")[0],if size==20{fit}else if mode=="safe "{0}else{-40});}}}}
 let(d,p)=page("<div id=grid><div id=a>a</div></div>","#grid{display:grid;width:100px;grid-template-columns:100px;justify-items:safe self-end}#a{width:20px;min-width:140px;height:20px}");assert_eq!(rect(&d,&p,"a"),[0,0,140,20]);
}
#[test]
fn grid_flow_position_native_font_link_and_replaced_control_hits(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();for position in ["self-end","flex-end"]{for mode in ["safe","unsafe"]{let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;line-height:20px}}#grid{{position:absolute;left:100px;display:grid;width:100px;grid-template-columns:100px;justify-items:{mode} {position}}}#a{{width:140px;height:20px}}#field{{width:140px}}</style><div id=grid><a id=a href=flow-grid>Ao</a><input id=field value=kept></div>"));let p=build_viewport_with_fonts(&d,640,480,1.0,&HashMap::new(),&HashMap::new(),None,&fonts);assert_eq!(rect(&d,&p,"a")[0],if mode=="safe"{100}else{60});let run=p.runs.iter().find(|r|r.link.is_some()).unwrap();assert_eq!(p.link_at(run.x+1,run.y+1),Some("flow-grid"));let n=node(&d,"field");let c=p.controls.iter().find(|c|c.node==n).unwrap();assert_eq!(p.control_at(c.x+1,c.y+1),Some(n));}}
}
#[test]
fn grid_flow_position_fixed_tracks_and_non_grid_boundaries(){
 for position in ["self-end","flex-end"]{let(d,p)=page("<div id=grid><div id=a>a</div><div id=b>b</div></div><div id=plain><div id=block></div></div><div id=flex><div id=item></div></div>",&format!("#grid{{display:grid;width:110px;grid-template-columns:40px 60px;gap:10px;justify-items:{position}}}#a{{width:30px;height:20px}}#b{{width:20px;height:20px}}#plain,#flex{{width:180px;justify-items:{position}}}#block,#item{{width:48px;height:12px;justify-self:{position}}}#flex{{display:flex;align-items:start}}"));assert_eq!(rect(&d,&p,"a")[0],10);assert_eq!(rect(&d,&p,"b")[0],90);assert_eq!(rect(&d,&p,"block")[0],0);assert_eq!(rect(&d,&p,"item")[0],0);}
}

#[test]
fn place_items_grid_dual_axis_original_witness(){
 let(d,p)=page("<div id=grid><div id=a>a</div></div>","#grid{display:grid;width:100px;height:100px;grid-template-columns:100px;place-items:center}#a{width:20px;height:20px}");assert_eq!(rect(&d,&p,"a"),[40,40,20,20]);
}
#[test]
fn place_items_flex_cross_axis_original_witness(){
 let(d,p)=page("<div id=flex><div id=a>a</div></div>","#flex{display:flex;width:100px;height:100px;place-items:center}#a{flex:none;width:20px;height:20px}");assert_eq!(rect(&d,&p,"a"),[0,40,20,20]);
}


#[test]
fn place_items_grid_flex_geometry_matches_existing_longhands(){
 for zoom in [1.0,2.0]{for display in ["grid","flex"]{for(value,first,second)in[("center","center","center"),("end right","end","right"),("safe center unsafe self-end","safe center","unsafe self-end"),("flex-start flex-end","flex-start","flex-end")]{let html="<div id=box><div id=a>Ao</div><div id=b>Ao</div></div>";let rules=|decl:&str|format!("html,body{{margin:0;padding:0}}#box{{display:{display};width:100px;height:100px;grid-template-columns:100px;{decl}}}#box>div{{flex:none;width:20px;height:20px}}");let actual=crate::html::parse(&format!("<style>{}</style>{html}",rules(&format!("place-items:{value}"))));let expected=crate::html::parse(&format!("<style>{}</style>{html}",rules(&format!("align-items:{first};justify-items:{second}"))));let a=build_viewport(&actual,640,480,zoom,&HashMap::new(),&HashMap::new());let e=build_viewport(&expected,640,480,zoom,&HashMap::new(),&HashMap::new());for id in ["a","b"]{assert_eq!(rect(&actual,&a,id),rect(&expected,&e,id),"{display}/{value}/{zoom}");}assert_eq!(a.runs.iter().map(|r|(r.x,r.y,r.width())).collect::<Vec<_>>(),e.runs.iter().map(|r|(r.x,r.y,r.width())).collect::<Vec<_>>());}}}
}
#[test]
fn place_items_anonymous_inline_geometry_and_non_grid_justification(){
 let(_,a)=page("<div id=grid>Ao</div>","#grid{display:grid;width:100px;height:100px;grid-template-columns:100px;place-items:start end}");let(_,e)=page("<div id=grid>Ao</div>","#grid{display:grid;width:100px;height:100px;grid-template-columns:100px;align-items:start;justify-items:end}");assert_eq!(a.runs.len(),1);assert!(a.runs[0].width()<100);assert_eq!(a.runs[0].x,100-a.runs[0].width());assert_eq!((a.runs[0].x,a.runs[0].y),(e.runs[0].x,e.runs[0].y));
 let(d,p)=page("<div id=flex><div id=a>a</div></div>","#flex{display:flex;width:100px;height:100px;place-items:center right}#a{flex:none;width:20px;height:20px}");assert_eq!(rect(&d,&p,"a"),[0,40,20,20]);
}
#[test]
fn place_items_native_font_link_and_control_hit_movement(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();for display in ["grid","flex"]{let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;line-height:20px}}#box{{display:{display};width:100px;height:100px;grid-template-columns:100px;place-items:center}}#a{{flex:none;width:20px;height:20px}}#field{{flex:none;width:20px}}</style><div id=box><a id=a href=place-items-link>Ao</a><input id=field value=kept></div>"));let p=build_viewport_with_fonts(&d,640,480,1.0,&HashMap::new(),&HashMap::new(),None,&fonts);let b=rect(&d,&p,"a");assert!(b[1]>0);let run=p.runs.iter().find(|r|r.link.is_some()).unwrap();assert_eq!(p.link_at(run.x+1,run.y+1),Some("place-items-link"));let n=node(&d,"field");let c=p.controls.iter().find(|c|c.node==n).unwrap();assert_eq!(p.control_at(c.x+1,c.y+1),Some(n));}
}

#[test]
fn place_self_grid_dual_axis_original_witness(){
 let(d,p)=page("<div id=grid><div id=a>a</div></div>","#grid{display:grid;width:100px;height:100px;grid-template-columns:100px;align-items:start;justify-items:start}#a{place-self:center;width:20px;height:20px}");assert_eq!(rect(&d,&p,"a"),[40,40,20,20]);
}
#[test]
fn place_self_flex_cross_axis_original_witness(){
 let(d,p)=page("<div id=flex><div id=a>a</div></div>","#flex{display:flex;width:100px;height:100px;align-items:start}#a{place-self:center;flex:none;width:20px;height:20px}");assert_eq!(rect(&d,&p,"a"),[0,40,20,20]);
}

#[test]
fn place_self_grid_flex_longhand_equivalence_and_auto_defaults(){
 for zoom in [1.0,2.0]{for display in ["grid","flex"]{for(value,first,second)in[("center","center","center"),("end right","end","right"),("safe center unsafe self-end","safe center","unsafe self-end"),("auto","auto","auto"),("auto right","auto","right"),("center auto","center","auto"),("safe normal","safe normal","safe normal")]{let html="<div id=box><div id=a>Ao</div><div id=b>Ao</div></div>";let rules=|decl:&str|format!("html,body{{margin:0;padding:0}}#box{{display:{display};width:100px;height:100px;grid-template-columns:100px;align-items:end;justify-items:right}}#box>div{{flex:none;width:20px;height:20px;{decl}}}");let actual=crate::html::parse(&format!("<style>{}</style>{html}",rules(&format!("place-self:{value}"))));let expected=crate::html::parse(&format!("<style>{}</style>{html}",rules(&format!("align-self:{first};justify-self:{second}"))));let a=build_viewport(&actual,640,480,zoom,&HashMap::new(),&HashMap::new());let e=build_viewport(&expected,640,480,zoom,&HashMap::new(),&HashMap::new());for id in ["a","b"]{assert_eq!(rect(&actual,&a,id),rect(&expected,&e,id),"{display}/{value}/{zoom}");}assert_eq!(a.runs.iter().map(|r|(r.x,r.y,r.width())).collect::<Vec<_>>(),e.runs.iter().map(|r|(r.x,r.y,r.width())).collect::<Vec<_>>());}}}
 let(d,p)=page("<div id=grid><div id=a>a</div></div>","#grid{display:grid;width:100px;height:100px;grid-template-columns:100px;place-items:end right}#a{width:20px;height:20px;place-self:center;place-self:auto}");assert_eq!(rect(&d,&p,"a"),[80,80,20,20]);
}
#[test]
fn place_self_overflow_auto_margins_constraints_and_child_defaults(){
 for mode in ["safe","unsafe"]{let(d,p)=page("<div id=grid><div id=a>a</div></div>",&format!("#grid{{display:grid;width:100px;grid-template-columns:100px;align-items:start;justify-items:start}}#a{{place-self:start {mode} end;width:140px;height:20px;margin-left:auto;margin-right:auto}}"));assert_eq!(rect(&d,&p,"a")[0],if mode=="safe"{0}else{-40});}
 let(d,p)=page("<div id=grid><div id=a>a</div></div>","#grid{display:grid;width:100px;grid-template-columns:100px}#a{place-self:start right;width:20px;min-width:40px;height:20px;margin-left:auto;margin-right:auto}");assert_eq!(rect(&d,&p,"a"),[30,0,40,20]);
 let(_,actual)=page("<div id=grid>Ao</div>","#grid{display:grid;width:100px;grid-template-columns:100px;place-self:end right;place-items:start}");let(_,expected)=page("<div id=grid>Ao</div>","#grid{display:grid;width:100px;grid-template-columns:100px;place-items:start}");assert_eq!(actual.runs.iter().map(|r|(r.x,r.y)).collect::<Vec<_>>(),expected.runs.iter().map(|r|(r.x,r.y)).collect::<Vec<_>>());assert_eq!(actual.runs[0].x,0);
}
#[test]
fn place_self_native_font_link_and_control_hits(){
 let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();for display in ["grid","flex"]{let d=crate::html::parse(&format!("<style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;line-height:20px}}#box{{display:{display};width:100px;height:100px;grid-template-columns:100px;place-items:start}}#a{{flex:none;width:20px;height:20px;place-self:center}}#field{{flex:none;width:20px;place-self:center}}</style><div id=box><a id=a href=place-self-link>Ao</a><input id=field value=kept></div>"));let p=build_viewport_with_fonts(&d,640,480,1.0,&HashMap::new(),&HashMap::new(),None,&fonts);let b=rect(&d,&p,"a");assert!(b[1]>0);let run=p.runs.iter().find(|r|r.link.is_some()).unwrap();assert_eq!(p.link_at(run.x+1,run.y+1),Some("place-self-link"));let n=node(&d,"field");let c=p.controls.iter().find(|c|c.node==n).unwrap();assert_eq!(p.control_at(c.x+1,c.y+1),Some(n));}
}
