//! Original short-line contribution and signed-leading geometry witnesses.
use super::*;

fn page(content:&str, value:&str, rules:&str, zoom:f32, fonts:&Book)->(Document,Layout) {
    let d=crate::html::parse(&format!("<!doctype html><style>html,body{{margin:0;padding:0}}body{{padding-top:40px;font:16px Geometry;line-height:{value}}}{rules}</style><body>{content}</body>"));
    let p=build_viewport_with_fonts(&d,600,480,zoom,&HashMap::new(),&HashMap::new(),None,fonts);
    (d,p)
}

#[test]
fn negative_leading_bitmap_short_and_zero_lines_keep_ink_and_used_spacing() {
    for zoom in [1.0,2.0] { for (value,height) in [("0",0),("1px",1),("9px",9),("10px",10),("17px",17),("18px",18),("0.625",10),("62.5%",10)] {
        let (_,p)=page("a<br>b",value,"",zoom,&Book::empty());
        let z=zoom as i32;let used=height*z;let glyph=18*z;let above=(used-glyph).div_euclid(2);
        assert_eq!(p.runs.len(),2,"{value}/{zoom}");
        assert_eq!(p.runs[0].y,40*z+above,"{value}/{zoom}");
        assert_eq!(p.runs[1].y-p.runs[0].y,used,"{value}/{zoom}");
        assert_eq!(p.runs[0].height(),glyph);
        assert_eq!(p.runs[0].ascent(),14*z);
    }}
}

#[test]
fn negative_leading_native_first_font_bounds_keep_fallback_ink_separate() {
    let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();
    for zoom in [1.0,2.0] { for height in [0,1,9,10] { for content in ["Ao<br>Ao","a<br>b"] {
        let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,16.0*zoom).unwrap();let (a,d)=font.metrics();let used=(height as f32*zoom) as i32;
        let (_,p)=page(content,&format!("{height}px"),"",zoom,&fonts);
        assert_eq!(p.runs.len(),2);
        assert_eq!(p.runs[0].y+p.runs[0].ascent(),(40.0*zoom) as i32+a+(used-a-d).div_euclid(2),"{height}/{zoom}/{content}");
        assert_eq!(p.runs[1].y-p.runs[0].y,used);
        let text=if content.starts_with("Ao") {"Ao"}else{"a"};
        assert_eq!(p.runs[0].height(),font.shape(text).height());
    }}}
}

#[test]
fn negative_leading_zero_empty_breaks_and_phantom_blocks_do_not_add_pixels() {
    for content in ["<br><br>a","<div></div><div>   </div>a","a<br><br>b"] {
        let (_,p)=page(content,"0","",1.0,&Book::empty());
        assert!(!p.runs.is_empty());
        assert!(p.runs.iter().all(|r|r.y==31),"{content}");
    }
}

#[test]
fn negative_leading_soft_wrap_uses_short_line_steps() {
    for zoom in [1.0,2.0] {
        let (_,p)=page("aa aa aa","10px","body{width:13px}",zoom,&Book::empty());
        assert_eq!(p.runs.len(),3);
        for (i,r) in p.runs.iter().enumerate() {assert_eq!(r.y,((36+i as i32*10) as f32*zoom) as i32);}
    }
}

#[test]
fn negative_leading_auto_block_height_tracks_contribution_not_ink() {
    for height in [0,1,10] {
        let (d,p)=page("<div id=box>a<br>b</div>",&format!("{height}px"),"",1.0,&Book::empty());
        let node=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("box")).unwrap();
        let box_=p.border_rects[node].unwrap();
        assert_eq!((box_.y,box_.height),(40,2*height));
        assert_eq!(p.runs[0].height(),18);
        assert!(p.runs[0].y<box_.y);
    }
}

#[test]
fn negative_leading_root_and_larger_participants_still_expand_line_bounds() {
    let (_,p)=page("<span style='line-height:0'>a<br>b</span>","40px","",1.0,&Book::empty());
    assert_eq!(p.runs[1].y-p.runs[0].y,40);
    assert_eq!(p.runs[0].y,51);
    let (_,p)=page("<span style='line-height:40px'>a<br>b</span>","0","",1.0,&Book::empty());
    assert_eq!(p.runs[1].y-p.runs[0].y,40);
    assert_eq!(p.runs[0].y,51);
    let (_,p)=page("<input style='width:30px;height:30px'>a<br>b","0","",1.0,&Book::empty());
    assert_eq!(p.controls[0].height,30);
    assert_eq!(p.controls[0].y,40);
    assert_eq!(p.runs[0].y+p.runs[0].ascent(),70);
    assert_eq!(p.controls[0].width,30);
    assert_eq!(p.control_at(29,69),Some(p.controls[0].node));
    // The later zero-spaced line paints over the left part of the control.
    assert_eq!(p.control_at(1,69),None);
}

#[test]
fn negative_leading_ink_links_caret_and_advances_remain_native() {
    for value in ["0","1px","10px"] {
        let (_,p)=page("<a href='short-line'>ab</a>",value,"",1.0,&Book::empty());let r=&p.runs[0];
        assert_eq!(r.width(),24);assert_eq!(r.character_x(0),0);assert_eq!(r.character_x(2),24);
        assert_eq!(p.link_at(r.x+1,r.y+1),Some("short-line"));
        assert_eq!(p.link_at(r.x+23,r.y+17),Some("short-line"));
        assert_eq!(r.height(),18);
    }
}

#[test]
fn negative_leading_normal_keyword_keeps_its_existing_envelope() {
    let (_,normal)=page("a<br>b","normal","",1.0,&Book::empty());
    assert_eq!(normal.runs[0].y,41);assert_eq!(normal.runs[1].y-normal.runs[0].y,20);
    let (_,nested)=page("<span style='line-height:normal'>a<br>b</span>","0","",1.0,&Book::empty());
    assert_eq!(nested.runs[0].y,41);assert_eq!(nested.runs[1].y-nested.runs[0].y,20);
}

#[test]
fn negative_leading_missing_image_placeholder_keeps_content_minimum_and_ratio() {
    for zoom in [1.0,2.0] { for height in [0,10,40] { for width in [None,Some(128)] {
        let width_rule=width.map_or(String::new(),|w|format!("width:{w}px"));
        let (d,p)=page(&format!("<img alt=x src=unloaded-original.ppm style='{width_rule}'>"),&format!("{height}px"),"",zoom,&Book::empty());
        let node=d.nodes.iter().position(|n|matches!(&n.kind,NodeKind::Element{tag,..} if tag=="img")).unwrap();
        let (w,h)=p.items.iter().find_map(|item|match item {PaintItem::Image{node:n,width,height,..} if *n==node=>Some((*width,*height)),_=>None}).unwrap();
        let natural=(20.0*zoom) as i32;let natural_height=natural.max((height as f32*zoom) as i32)+12;
        let expected_width=width.map_or(64,|v|(v as f32*zoom)as i32);
        let expected_height=if width.is_some() {natural_height*expected_width/64}else{natural_height};
        assert_eq!((w,h),(expected_width,expected_height),"{height}/{zoom}/{width:?}");
    }}}
}

#[test]
fn negative_leading_placeholder_preserves_admitted_large_font_metrics() {
    let mut bytes=crate::font::tests::fixture_font();
    let count=u16::from_be_bytes(bytes[4..6].try_into().unwrap()) as usize;
    for i in 0..count {
        let row=12+i*16;
        let at=u32::from_be_bytes(bytes[row+8..row+12].try_into().unwrap()) as usize;
        let len=u32::from_be_bytes(bytes[row+12..row+16].try_into().unwrap()) as usize;
        let tag:[u8;4]=bytes[row..row+4].try_into().unwrap();
        match &tag {
            b"head"=>bytes[at+18..at+20].copy_from_slice(&16u16.to_be_bytes()),
            b"hhea"=>{
                bytes[at+4..at+6].copy_from_slice(&2000i16.to_be_bytes());
                bytes[at+6..at+8].copy_from_slice(&(-2000i16).to_be_bytes());
                bytes[at+8..at+10].copy_from_slice(&0i16.to_be_bytes());
            },
            b"OS/2" if len>=74=>bytes[at+62..at+64].copy_from_slice(&0u16.to_be_bytes()),
            _=>{}
        }
    }
    let mut fonts=Book::empty();fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&bytes).unwrap())).unwrap();
    let font=FontSpec::new(&fonts,&["Geometry".into()],400,false,256.0).unwrap();assert_eq!(font.line_height(),64000);
    let (_,probe)=page("Ao","0","body{font-size:256px}",1.0,&fonts);
    assert_eq!(probe.runs[0].height(),font.height(),"actual page producer must use the admitted256px font metrics");
    for (value,expected_y,expected) in [("0",40,MAX_WIDTH),("normal",12028,20012)] {
        let (d,p)=page("<img alt=x src=unloaded-original.ppm>",value,"body{font-size:256px}",1.0,&fonts);
        let node=d.nodes.iter().position(|n|matches!(&n.kind,NodeKind::Element{tag,..} if tag=="img")).unwrap();
        let (y,height)=p.items.iter().find_map(|item|match item {PaintItem::Image{node:n,y,height,..} if *n==node=>Some((*y,*height)),_=>None}).unwrap();
        assert_eq!((y,height),(expected_y,expected),"{value}");
    }
}
