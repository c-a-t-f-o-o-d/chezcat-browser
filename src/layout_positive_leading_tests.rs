//! Original positive-leading and containing-block baseline witnesses.
use super::*;

fn page(content: &str, rules: &str, zoom: f32, fonts: &Book) -> Layout {
    let d = crate::html::parse(&format!("<!doctype html><style>html,body{{margin:0;padding:0}}body{{font:16px Geometry;line-height:40px}}{rules}</style><body>{content}</body>"));
    build_viewport_with_fonts(&d, 600, 480, zoom, &HashMap::new(), &HashMap::new(), None, fonts)
}

#[test]
fn positive_leading_bitmap_used_height_and_odd_pixel_split() {
    for zoom in [1.0, 2.0] {
        for (value, height) in [("40px", 40), ("2.5", 40), ("250%", 40), ("41px", 41), ("normal", 20)] {
            let p = page("a<br>b", &format!("body{{line-height:{value}}}"), zoom, &Book::empty());
            let used = (height as f32 * zoom) as i32;
            let glyph = (18.0 * zoom) as i32;
            assert_eq!(p.runs.len(), 2);
            assert_eq!(p.runs[0].y, (used - glyph) / 2, "{value}/{zoom}");
            assert_eq!(p.runs[1].y, used + (used - glyph) / 2);
        }
    }
}

#[test]
fn positive_leading_root_baseline_survives_smaller_descendants_and_wraps() {
    for zoom in [1.0, 2.0] {
        for (content, rules) in [("<span>a<br>b<br>c</span>", ""), ("<span>aa aa aa</span>", "body{width:13px}")] {
            let p = page(content, &format!("span{{font-size:8px;line-height:10px}}{rules}"), zoom, &Book::empty());
            assert_eq!(p.runs.len(), 3);
            for (index, run) in p.runs.iter().enumerate() {
                assert_eq!(run.y, ((18 + index as i32 * 40) as f32 * zoom) as i32);
                assert_eq!(run.y + run.ascent(), ((25 + index as i32 * 40) as f32 * zoom) as i32);
            }
        }
    }
}

#[test]
fn positive_leading_mixed_sizes_share_baseline_and_expand_both_bounds() {
    let p = page("a<span style='font-size:24px;line-height:80px'>b</span><br>c", "", 1.0, &Book::empty());
    assert_eq!(p.runs.len(), 3);
    assert_eq!((p.runs[0].y, p.runs[1].y), (33, 26));
    assert_eq!(p.runs[0].y + p.runs[0].ascent(), 47);
    assert_eq!(p.runs[1].y + p.runs[1].ascent(), 47);
    assert_eq!(p.runs[2].y, 91);
}

#[test]
fn positive_leading_native_first_font_metrics_and_zoom() {
    let mut fonts = Book::empty();
    fonts.add("Geometry".into(), 400, false, std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
    for zoom in [1.0, 2.0] {
        let font = FontSpec::new(&fonts, &["Geometry".into()], 400, false, 16.0 * zoom).unwrap();
        let (ascent, descent) = font.metrics();
        let height = (64.0 * zoom) as i32;
        let p = page("Ao<br>Ao", "body{line-height:64px}", zoom, &fonts);
        assert_eq!(p.runs.len(), 2);
        assert_eq!(p.runs[0].y + p.runs[0].ascent(), ascent + (height - ascent - descent) / 2);
        assert_eq!(p.runs[1].y - p.runs[0].y, height);
    }
}

#[test]
fn positive_leading_empty_and_phantom_lines_remain_distinct() {
    let p = page("<div></div><div> <span></span> </div>a", "", 1.0, &Book::empty());
    let control = page("a", "", 1.0, &Book::empty());
    assert_eq!(p.runs.len(), 1);
    assert_eq!(p.runs[0].y, control.runs[0].y);
    let p = page("<br><br>a", "", 1.0, &Book::empty());
    assert_eq!(p.runs.len(), 1);
    assert_eq!(p.runs[0].y, 91);
}

#[test]
fn positive_leading_nested_flex_grid_and_atomic_contexts_keep_root_metrics() {
    for content in ["<div>a</div>", "<div style='display:flex'><div>a</div></div>", "<div style='display:grid'><div>a</div></div>", "<span style='display:inline-block'>a</span>"] {
        let p = page(content, "", 1.0, &Book::empty());
        assert_eq!(p.runs.len(), 1);
        assert_eq!(p.runs[0].y, 11, "{content}");
    }
}

#[test]
fn positive_leading_link_geometry_moves_with_text_and_preserves_baseline() {
    let p = page("a<a href='leading-destination' style='font-size:8px;line-height:10px'>b</a>", "", 1.0, &Book::empty());
    assert_eq!(p.runs.len(), 2);
    let (a, b) = (&p.runs[0], &p.runs[1]);
    assert_eq!((a.y, b.y), (11, 18));
    assert_eq!(a.y + a.ascent(), b.y + b.ascent());
    assert_eq!(b.x, a.x + a.width());
    assert_eq!(p.link_at(b.x + 1, b.y + 1), Some("leading-destination"));
    assert_eq!(b.character_x(0), 0);
    assert_eq!(b.character_x(1), b.width());
}

#[test]
fn positive_leading_explicit_missing_glyph_keeps_first_font_layout_bounds() {
    let mut fonts = Book::empty();
    fonts.add("Geometry".into(), 400, false, std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
    let font = FontSpec::new(&fonts, &["Geometry".into()], 400, false, 32.0).unwrap();
    assert!(font.shape("a").height() > font.height(), "fixture must exercise larger fallback glyph metrics");
    let (ascent, descent) = font.metrics();
    for content in ["a<br>b", "Ao<br>Ao"] {
        let p = page(content, "body{line-height:32px}", 2.0, &fonts);
        assert_eq!(p.runs.len(), 2);
        assert_eq!(p.runs[0].y + p.runs[0].ascent(), ascent + (64 - ascent - descent) / 2);
        assert_eq!(p.runs[1].y - p.runs[0].y, 64, "{content}");
    }
}

#[test]
fn positive_leading_normal_missing_glyph_retains_admitted_metric_envelope() {
    let mut fonts = Book::empty();
    fonts.add("Geometry".into(), 400, false, std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
    let p = page("a<br>b", "body{line-height:normal}", 2.0, &fonts);
    let first_font = page("Ao<br>Ao", "body{line-height:normal}", 2.0, &fonts);
    assert_eq!(p.runs[1].y - p.runs[0].y, 41);
    assert_eq!(first_font.runs[1].y - first_font.runs[0].y, 40);
    assert_eq!(p.runs[0].y + p.runs[0].ascent(), 31);
}

#[test]
fn positive_leading_standalone_block_image_excludes_strut_and_restores_text_floor() {
    for zoom in [1.0, 2.0] { for height in [2, 120] {
        let d = crate::html::parse(&format!("<!doctype html><style>html,body,div,img{{margin:0;padding:0;border:0}}body{{font-size:16px;line-height:40px}}img{{display:block;width:2px;height:{height}px}}</style><body><div id=wrap><img src=original.ppm></div>a</body>"));
        let image = d.nodes.iter().position(|n| matches!(&n.kind, NodeKind::Element{tag,..} if tag=="img")).unwrap();
        let wrapper = (0..d.nodes.len()).find(|&n| d.attr(n,"id")==Some("wrap")).unwrap();
        let sizes = HashMap::from([(image,(2,2))]);
        let p = build_viewport(&d,600,480,zoom,&HashMap::new(),&sizes);
        let image_y = p.items.iter().find_map(|item| match item { PaintItem::Image{node,y,..} if *node==image => Some(*y), _=>None }).unwrap();
        assert_eq!(image_y,0);
        assert_eq!(p.border_rects[wrapper].unwrap().height,(height as f32*zoom)as i32);
        assert_eq!(p.runs.len(),1);
        assert_eq!(p.runs[0].y,((height+11)as f32*zoom)as i32);
    }}
}

#[test]
fn positive_leading_positioned_control_shell_preserves_outer_box_and_hit_edges() {
    for zoom in [1.0, 2.0] {
        let p = page("<button style='position:absolute;left:10px;top:10px;width:10px;height:0;padding:3px 0'>a</button>", "", zoom, &Book::empty());
        let c = &p.controls[0];
        let z = zoom as i32;
        assert_eq!((c.x,c.y,c.width,c.height),(10*z,10*z,10*z,6*z));
        assert_eq!(p.control_at(c.x+c.width-1,c.y+c.height-1),Some(c.node));
        assert_eq!(p.control_at(c.x,c.y+c.height),None);
    }
}

#[test]
fn positive_leading_flex_direct_control_keeps_padding_without_synthetic_descent() {
    for zoom in [1.0, 2.0] {
        let p = page("<div style='display:flex;align-items:flex-start'><button style='width:80px;height:24px;padding:3px 7px 5px 11px'>a</button></div>", "", zoom, &Book::empty());
        let c = &p.controls[0];
        let z = zoom as i32;
        assert_eq!((c.x,c.y,c.width,c.height),(0,0,98*z,32*z));
        assert_eq!(p.control_at(c.width-1,c.height-1),Some(c.node));
        assert_eq!(p.control_at(c.width,c.height-1),None);
    }
}

#[test]
fn positive_leading_grid_direct_controls_do_not_inflate_rows() {
    for zoom in [1.0, 2.0] {
        let p = page("<div style='display:grid;grid-template-columns:100px;gap:10px'><input style='width:10px;height:6px'><input style='width:10px;height:6px'></div>", "", zoom, &Book::empty());
        let z = zoom as i32;
        assert_eq!(p.controls.len(),2);
        assert_eq!((p.controls[0].y,p.controls[0].height),(0,6*z));
        assert_eq!((p.controls[1].y,p.controls[1].height),(16*z,6*z));
        for c in &p.controls { assert_eq!(p.control_at(c.x+1,c.y+1),Some(c.node)); }
    }
}

#[test]
fn positive_leading_actual_item_text_roots_keep_their_struts() {
    for zoom in [1.0, 2.0] {
        for content in [
            "<div style='display:flex'>a</div>",
            "<div style='display:flex'><span>a</span></div>",
            "<div style='display:grid;grid-template-columns:100px'>a</div>",
            "<div style='display:grid;grid-template-columns:100px'><span>a</span></div>",
            "<div style='position:absolute;top:0'>a</div>",
        ] {
            let p = page(content,"",zoom,&Book::empty());
            assert_eq!(p.runs.len(),1,"{content}");
            assert_eq!(p.runs[0].y,(11.0*zoom) as i32,"{content}/{zoom}");
        }
    }
}
