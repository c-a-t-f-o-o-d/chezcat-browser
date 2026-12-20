//! Actual typed sizing arithmetic tracks real reference boxes and native hits.
use super::*;
#[test]
fn sizing_math_actual_app_calculated_width_and_gap_update_pixels_geometry_and_link_hits() {
    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let fixture = Fixture(std::env::temp_dir().join(format!(
        "chezcat-sizing-math-app-{}.html",
        std::process::id()
    )));
    std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Variable ready</title><style>
html,body{margin:0;background:#ffffff}#run{position:absolute;left:20px;top:20px;width:180px;height:32px}#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}#host{position:absolute;left:20px;top:110px;width:220px;height:80px}#row{position:absolute;left:0;top:0;--guide:100px;--gap:calc(1px + 9px);--display:flex;display:var(--display);width:calc(100% - var(--guide));height:calc(30px + 20px);gap:var(--gap)}#first{flex:0 0 calc(20px + 20px);height:40px;background:#e03040}#link{display:block;flex:0 0 40px;height:40px;background:#20a040}
</style></head><body><button id=run type=button>Resize variables</button><input id=neighbor value=seed><div id=host><div id=row><div id=first></div><a id=link href=#destination>Link</a></div></div><div id=destination></div><script>
document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'native variable trigger';var row=document.getElementById('row');if(row.getBoundingClientRect().width!==120)throw 'real initial substituted width';row.style.setProperty('--guide','40px');row.style.setProperty('--gap','calc(10px + 20px)');if(row.getBoundingClientRect().width!==180)throw 'real changed substituted width';document.title='Variable delivered';};
</script></body></html>"#).unwrap();
    let mut app = App::new();
    app.resize(640, 360);
    app.set_javascript_enabled(true);
    app.open(&fixture.0);
    assert!(!app.failed && !app.is_loading(), "{}", app.status);
    let id = |app: &App, name: &str| {
        (0..app.document.nodes.len())
            .find(|&n| app.document.attr(n, "id") == Some(name))
            .unwrap()
    };
    let neighbor = id(&app, "neighbor");
    let run = id(&app, "run");
    let link = id(&app, "link");
    let control = app
        .page
        .controls
        .iter()
        .find(|c| c.node == neighbor)
        .unwrap();
    let (x, y) = (
        control.x + 12,
        app.content_top() + control.y + 12 - app.scroll,
    );
    app.pointer_down(x, y, false);
    app.pointer_up(x, y);
    app.paste("edited native");
    let value = &app.forms.controls[&neighbor].value;
    let editor = (value.text(), value.cursor, value.anchor, value.offset);
    assert_eq!(app.page.link_node_at(75, 125), Some(link));
    {
        let canvas = app.draw();
        assert_eq!(
            canvas.pixels[(app.content_top() + 125 - app.scroll) as usize * canvas.width + 75]
                & 0xffffff,
            0x20a040
        );
    }
    let control = app.page.controls.iter().find(|c| c.node == run).unwrap();
    let (x, y) = (
        control.x + 12,
        app.content_top() + control.y + 12 - app.scroll,
    );
    app.pointer_down(x, y, false);
    app.pointer_up(x, y);
    assert_eq!(
        app.document.title,
        "Variable delivered",
        "{}",
        app.scripting.as_ref().unwrap().report()
    );
    assert_eq!(
        app.scripting.as_ref().unwrap().error_count(),
        0,
        "{}",
        app.scripting.as_ref().unwrap().report()
    );
    let value = &app.forms.controls[&neighbor].value;
    assert_eq!(
        (value.text(), value.cursor, value.anchor, value.offset),
        editor
    );
    assert_eq!(app.page.link_node_at(95, 125), Some(link));
    assert_eq!(app.page.link_node_at(75, 125), None);
    let canvas = app.draw();
    assert_eq!(
        canvas.pixels[(app.content_top() + 125 - app.scroll) as usize * canvas.width + 95]
            & 0xffffff,
        0x20a040
    );
    assert_eq!(
        canvas.pixels[(app.content_top() + 125 - app.scroll) as usize * canvas.width + 75]
            & 0xffffff,
        0xffffff
    );
    let y = app.content_top() + 125 - app.scroll;
    app.pointer_down(95, y, false);
    app.pointer_up(95, y);
    assert_eq!(app.location.fragment.as_deref(), Some("destination"));
}


#[test]
fn physical_css_panel_actual_app_geometry_pixels_input_scroll_resize_and_measurement() {
    struct Fixture(PathBuf);impl Drop for Fixture {fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
    let fixture=Fixture(std::env::temp_dir().join(format!("chezcat-physical-css-panel-{}.html",std::process::id())));
    std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Physical panel ready</title><style>
html,body{margin:0;padding:0;background:#ffffff}
#run{position:absolute;left:20px;top:20px;width:180px;height:32px}
#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
#host{position:absolute;left:.25in;top:1.25in;width:50vw;height:80px}
#row{position:absolute;left:0;top:0;display:flex;width:calc(100% - var(--guide));height:.5in;gap:var(--gap);font-size:.125in}
#first{flex:0 0 .5in;height:12.7mm;background:#e03040}
#link{display:block;flex:0 0 1.27cm;height:50.8Q;background:#20a040}
</style></head><body><button id=run type=button>Resize physical panel</button><form id=form><input id=neighbor name=neighbor value=seed></form><div id=host><div id=row style="--guide:calc(.5in + 1.27cm);--gap:calc(25.4Q - 4px)"><div id=first></div><a id=link href=#destination>Link</a></div></div><div id=destination style="height:2000px"></div><script>
var links=0;
document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'native physical link';e.preventDefault();links++;document.title='Physical link '+links;};
document.getElementById('run').onclick=function(e){
 if(!e.isTrusted)throw 'native physical panel trigger';
 var row=document.getElementById('row'),s=row.style,attr=row.getAttributeNode('style');
 if(row.getBoundingClientRect().width!==224)throw 'initial physical width';
 s.setProperty('--guide','1.27cm');s.setProperty('--gap','calc(25.4Q + 12px)');
 if(row.getBoundingClientRect().width!==272)throw 'changed physical width';
 if(row.getAttributeNode('style')!==attr||attr.ownerElement!==row)throw 'native physical Attr identity';
 document.title='Physical panel changed';
};
</script></body></html>"#).unwrap();
    let mut app=App::new();app.resize(640,360);app.set_javascript_enabled(true);app.open(&fixture.0);
    assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    let id=|app:&App,name:&str|(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(name)).unwrap();
    let row=id(&app,"row");let link=id(&app,"link");let neighbor=id(&app,"neighbor");let run=id(&app,"run");
    let signature=|a:&App|format!("{:?}|{:?}",a.page.border_rects,a.page.items);
    let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
    for _ in 0..7 {let start=std::time::Instant::now();for _ in 0..3 {app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}
    times.sort_unstable();println!("physical-css App: median_us_per_3_reflows={} batches={times:?}",times[3]);
    println!("physical-css observed row={:?} link={:?}",app.page.border_rects[row],app.page.border_rects[link]);
    assert_eq!(app.page.border_rects[row].unwrap().width,224);
    let scene=|app:&mut App,x:i32|{
        let r=app.page.border_rects[link].unwrap();assert_eq!((r.x,r.y,r.width,r.height),(x,120,48,48));
        assert_eq!(app.page.link_node_at(x+35,155),Some(link));
        let canvas=app.draw();assert_eq!(canvas.pixels[(app.content_top()+155-app.scroll)as usize*canvas.width+(x+35)as usize]&0xffffff,0x20a040);
    };
    scene(&mut app,92);
    let click_control=|app:&mut App,node:usize|{let c=app.page.controls.iter().find(|c|c.node==node).unwrap();let(x,y)=(c.x+12,app.content_top()+c.y+12-app.scroll);app.pointer_down(x,y,false);app.pointer_up(x,y);};
    click_control(&mut app,neighbor);app.paste("physical editor kept");
    let editor=|app:&App|{let c=&app.forms.controls[&neighbor];(c.value.text(),c.value.cursor,c.value.anchor,c.value.offset,c.dirty_value,c.owner)};
    let kept=editor(&app);click_control(&mut app,run);
    assert_eq!(app.document.title,"Physical panel changed","{}",app.scripting.as_ref().unwrap().report());
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    assert_eq!(app.page.border_rects[row].unwrap().width,272);scene(&mut app,108);assert_eq!(editor(&app),kept);
    for(width,height,expected)in[(480,440,192),(640,360,272)] {
        app.resize(width,height);app.set_scroll(30);assert_eq!(app.scroll,30);
        assert_eq!(app.page.border_rects[row].unwrap().width,expected);scene(&mut app,108);
        let y=app.content_top()+155-app.scroll;
        let(action,hit)=app.primary_anchor_down(143,y,false);assert!(matches!(action,PlatformAction::None));
        let hit=hit.expect("Visible physical link must admit native down");assert!(app.anchor_hit_valid(&hit,143,y,false,0));app.pointer_cancel();
        let mouse=crate::scripting::AnchorMouseInput{screen_x:143.0,screen_y:y as f64,..Default::default()};
        assert!(matches!(app.activate_anchor(hit,143,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));
        assert!(app.document.title.starts_with("Physical link "));assert_eq!(editor(&app),kept);
    }
    assert_eq!(app.document.title,"Physical link 2");
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}


#[test]
fn calculated_leading_actual_app_multiline_geometry_pixels_trusted_input_scroll_resize_and_measurement() {
    struct Fixture(PathBuf);impl Drop for Fixture {fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
    let fixture=Fixture(std::env::temp_dir().join(format!("chezcat-calculated-leading-{}.html",std::process::id())));
    std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Calculated leading ready</title><style>
html{font-size:20px}body{margin:0;padding:0;background:#ffffff;font-family:Geometry}
#run{position:absolute;left:20px;top:20px;width:180px;height:32px}
#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
.host{position:absolute;top:120px;width:140px;font-size:12px}
.host a{display:block;box-sizing:border-box;width:calc(25vw - 20px);padding:2px;border:1px solid #204060;background:#20a040;color:white;font-size:18px}
#factor{left:20px;line-height:var(--leading)}#twin{left:180px;line-height:2}#length{left:340px;line-height:calc(100% + 1em)}
</style></head><body><button id=run type=button>Change leading</button><form><input id=neighbor name=neighbor value=seed></form><div id=factor class=host style="--leading:calc(1 + 1)"><a id=link href=#destination>AV<br>AV</a></div><div id=twin class=host><a id=literal href=#destination>AV<br>AV</a></div><div id=length class=host><a id=absolute href=#destination>AV<br>AV</a></div><div id=destination style="height:2000px"></div><script>
var links=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted leading link';e.preventDefault();links++;document.title='Leading link '+links;};
document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'trusted leading control';var x=document.getElementById('factor'),a=x.getAttributeNode('style');x.style.setProperty('--leading','calc(1 + 2)');document.getElementById('twin').style.lineHeight='3';if(x.getAttributeNode('style')!==a||a.ownerElement!==x)throw 'leading Attr identity';document.title='Leading changed';};
</script></body></html>"#).unwrap();
    let mut app=App::new();app.base_fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();app.fonts=app.base_fonts.clone();
    app.resize(640,360);app.set_javascript_enabled(true);app.open(&fixture.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    let id=|a:&App,name:&str|(0..a.document.nodes.len()).find(|&n|a.document.attr(n,"id")==Some(name)).unwrap();
    let link=id(&app,"link");let literal=id(&app,"literal");let absolute=id(&app,"absolute");let run=id(&app,"run");let neighbor=id(&app,"neighbor");
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    let signature=|a:&App|format!("{:?}|{:?}",a.page.border_rects,a.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
    for _ in 0..7 {let start=std::time::Instant::now();for _ in 0..3 {app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}
    times.sort_unstable();println!("calculated-leading App: median_us_per_3_reflows={} batches={times:?}",times[3]);
    println!("calculated-leading observed factor={:?} twin={:?} length={:?}",app.page.border_rects[link],app.page.border_rects[literal],app.page.border_rects[absolute]);
    assert_eq!(app.page.border_rects[literal].unwrap().height,78,"Existing literal twin must establish the two-line fixture");
    let scene=|a:&mut App,height:i32,width:i32|{
        let r=a.page.border_rects[link].unwrap();let t=a.page.border_rects[literal].unwrap();
        assert_eq!((r.x,r.y,r.width,r.height),(20,120,width,height));assert_eq!((t.width,t.height),(width,height));
        assert_eq!(a.page.link_node_at(30,120+height-2),Some(link));assert_eq!(a.page.link_node_at(30,120+height),None);
        let canvas=a.draw();let crop=|x:i32|(0..height).flat_map(|dy|(0..width).map(move|dx|(dx,dy))).map(|(dx,dy)|canvas.pixels[(a.content_top()+120+dy-a.scroll)as usize*canvas.width+(x+dx)as usize]).collect::<Vec<_>>();
        let actual=crop(20);assert!(actual.iter().any(|p|p&0xffffff==0xffffff),"Actual text ink");assert_eq!(actual,crop(180));
        assert_eq!(canvas.pixels[(a.content_top()+120+height/2-a.scroll)as usize*canvas.width+(20+width-10)as usize]&0xffffff,0x20a040);
    };
    scene(&mut app,78,140);assert_eq!(app.page.border_rects[absolute].unwrap().height,54);
    let click=|a:&mut App,n:usize|{let c=a.page.controls.iter().find(|c|c.node==n).unwrap();let(x,y)=(c.x+12,a.content_top()+c.y+12-a.scroll);a.pointer_down(x,y,false);a.pointer_up(x,y);};
    click(&mut app,neighbor);app.paste("leading editor retained");let editor=|a:&App|{let c=&a.forms.controls[&neighbor];(c.value.text(),c.value.cursor,c.value.anchor,c.value.offset,c.dirty_value,c.owner)};let kept=editor(&app);
    click(&mut app,run);assert_eq!(app.document.title,"Leading changed","{}",app.scripting.as_ref().unwrap().report());scene(&mut app,114,140);assert_eq!(editor(&app),kept);
    for(width,height,box_width)in[(560,440,120),(640,360,140)] {
        app.resize(width,height);app.set_scroll(30);assert_eq!(app.scroll,30);scene(&mut app,114,box_width);assert_eq!(editor(&app),kept);
        let y=app.content_top()+220-app.scroll;let(action,hit)=app.primary_anchor_down(30,y,false);assert!(matches!(action,PlatformAction::None));let hit=hit.expect("Visible native leading link");assert!(app.anchor_hit_valid(&hit,30,y,false,0));app.pointer_cancel();
        let mouse=crate::scripting::AnchorMouseInput{screen_x:30.0,screen_y:y as f64,..Default::default()};assert!(matches!(app.activate_anchor(hit,30,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));
    }
    assert_eq!(app.document.title,"Leading link 2");assert_eq!(editor(&app),kept);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}


#[test]
fn viewport_leading_actual_app_multiline_geometry_pixels_trusted_input_scroll_resize_and_measurement() {
    struct Fixture(PathBuf);impl Drop for Fixture {fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
    let fixture=Fixture(std::env::temp_dir().join(format!("chezcat-viewport-leading-{}.html",std::process::id())));
    std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Viewport leading ready</title><style>
html{font-size:20px}body{margin:0;padding:0;background:#ffffff;font-family:Geometry}
#run{position:absolute;left:20px;top:20px;width:180px;height:32px}
#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
.host{position:absolute;top:120px;width:140px;font-size:12px}
.host a{display:block;box-sizing:border-box;width:calc(25vw - 20px);padding:2px;border:1px solid #204060;background:#20a040;color:white;font-size:18px}
#factor{left:20px;line-height:var(--leading)}#twin{left:180px;line-height:36px}#length{left:340px;line-height:calc(5vh + 6px)}
@media(max-width:600px){#twin{line-height:32px}}#twin.changed{line-height:54px}@media(min-height:400px){#twin.changed{line-height:58px}}
</style></head><body><button id=run type=button>Change leading</button><form><input id=neighbor name=neighbor value=seed></form><div id=factor class=host style="--leading:calc(5vw + 4px)"><a id=link href=#destination>AV<br>AV</a></div><div id=twin class=host><a id=literal href=#destination>AV<br>AV</a></div><div id=length class=host><a id=absolute href=#destination>AV<br>AV</a></div><div id=destination style="height:2000px"></div><script>
var links=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted leading link';e.preventDefault();links++;document.title='Leading link '+links;};
document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'trusted leading control';var x=document.getElementById('factor'),a=x.getAttributeNode('style');x.style.setProperty('--leading','calc(5vh + 36px)');document.getElementById('twin').className='host changed';if(x.getAttributeNode('style')!==a||a.ownerElement!==x)throw 'leading Attr identity';document.title='Leading changed';};
</script></body></html>"#).unwrap();
    let mut app=App::new();app.base_fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();app.fonts=app.base_fonts.clone();
    let chrome=app.height-app.viewport_height();app.resize(640,360+chrome);assert_eq!(app.viewport_height(),360);app.set_javascript_enabled(true);app.open(&fixture.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    let id=|a:&App,name:&str|(0..a.document.nodes.len()).find(|&n|a.document.attr(n,"id")==Some(name)).unwrap();
    let link=id(&app,"link");let literal=id(&app,"literal");let absolute=id(&app,"absolute");let run=id(&app,"run");let neighbor=id(&app,"neighbor");
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    let signature=|a:&App|format!("{:?}|{:?}",a.page.border_rects,a.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
    for _ in 0..7 {let start=std::time::Instant::now();for _ in 0..3 {app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}
    times.sort_unstable();println!("viewport-leading App: median_us_per_3_reflows={} batches={times:?}",times[3]);
    println!("viewport-leading observed factor={:?} twin={:?} length={:?}",app.page.border_rects[link],app.page.border_rects[literal],app.page.border_rects[absolute]);
    assert_eq!(app.page.border_rects[literal].unwrap().height,78,"Existing literal twin must establish the two-line fixture");
    let scene=|a:&mut App,height:i32,width:i32|{
        let r=a.page.border_rects[link].unwrap();let t=a.page.border_rects[literal].unwrap();
        assert_eq!((r.x,r.y,r.width,r.height),(20,120,width,height));assert_eq!((t.width,t.height),(width,height));
        assert_eq!(a.page.link_node_at(30,120+height-2),Some(link));assert_eq!(a.page.link_node_at(30,120+height),None);
        let canvas=a.draw();let crop=|x:i32|(0..height).flat_map(|dy|(0..width).map(move|dx|(dx,dy))).map(|(dx,dy)|canvas.pixels[(a.content_top()+120+dy-a.scroll)as usize*canvas.width+(x+dx)as usize]).collect::<Vec<_>>();
        let actual=crop(20);assert!(actual.iter().any(|p|p&0xffffff==0xffffff),"Actual text ink");assert_eq!(actual,crop(180));
        assert_eq!(canvas.pixels[(a.content_top()+120+height/2-a.scroll)as usize*canvas.width+(20+width-10)as usize]&0xffffff,0x20a040);
    };
    scene(&mut app,78,140);assert_eq!(app.page.border_rects[absolute].unwrap().height,54);
    app.resize(560,440+chrome);assert_eq!(app.viewport_height(),440);scene(&mut app,70,120);assert_eq!(app.page.border_rects[absolute].unwrap().height,62);
    app.resize(640,360+chrome);assert_eq!(app.viewport_height(),360);scene(&mut app,78,140);assert_eq!(app.page.border_rects[absolute].unwrap().height,54);
    let click=|a:&mut App,n:usize|{let c=a.page.controls.iter().find(|c|c.node==n).unwrap();let(x,y)=(c.x+12,a.content_top()+c.y+12-a.scroll);a.pointer_down(x,y,false);a.pointer_up(x,y);};
    click(&mut app,neighbor);app.paste("leading editor retained");let editor=|a:&App|{let c=&a.forms.controls[&neighbor];(c.value.text(),c.value.cursor,c.value.anchor,c.value.offset,c.dirty_value,c.owner)};let kept=editor(&app);
    click(&mut app,run);assert_eq!(app.document.title,"Leading changed","{}",app.scripting.as_ref().unwrap().report());scene(&mut app,114,140);assert_eq!(editor(&app),kept);
    for(width,height,box_width)in[(560,440,120),(640,360,140)] {
        app.resize(width,height+chrome);assert_eq!(app.viewport_height(),height);app.set_scroll(30);assert_eq!(app.scroll,30);scene(&mut app,if height==440{122}else{114},box_width);assert_eq!(app.page.border_rects[absolute].unwrap().height,if height==440{62}else{54});assert_eq!(editor(&app),kept);
        let y=app.content_top()+220-app.scroll;let(action,hit)=app.primary_anchor_down(30,y,false);assert!(matches!(action,PlatformAction::None));let hit=hit.expect("Visible native leading link");assert!(app.anchor_hit_valid(&hit,30,y,false,0));app.pointer_cancel();
        let mouse=crate::scripting::AnchorMouseInput{screen_x:30.0,screen_y:y as f64,..Default::default()};assert!(matches!(app.activate_anchor(hit,30,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));
    }
    assert_eq!(app.document.title,"Leading link 2");assert_eq!(editor(&app),kept);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}


#[test]
fn decoded_video_actual_app_constraints_preserve_frame_pixels_input_scroll_resize_and_measurement() {
    struct Fixture(PathBuf);impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_file(self.0.join("index.html"));let _=std::fs::remove_file(self.0.join("scene-intra.ivf"));let _=std::fs::remove_dir(&self.0);}}
    let fixture=Fixture(std::env::temp_dir().join(format!("chezcat-decoded-video-{}",std::process::id())));std::fs::create_dir(&fixture.0).unwrap();
    std::fs::write(fixture.0.join("scene-intra.ivf"),include_bytes!("../tools/fixtures/scene-intra.ivf")).unwrap();
    std::fs::write(fixture.0.join("index.html"),r#"<!doctype html><html><head><title>Video ready</title><meta http-equiv="Content-Security-Policy" content="media-src 'self'"><style>
html,body{margin:0;padding:0;background:white}#run{position:absolute;left:20px;top:20px;width:180px;height:32px}#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
#article{position:absolute;left:20px;top:120px;width:200px;height:160px}video{display:block;max-height:24px;padding:4px;border:2px solid #204060;background:#20a040;object-fit:fill}#link{position:absolute;left:300px;top:120px;display:block;width:80px;height:32px;background:#20a040}#tail{height:2000px}
</style></head><body><button id=run type=button>Resize video</button><form><input id=neighbor name=neighbor value=seed></form><section id=article><video id=video src=scene-intra.ivf></video></section><a id=link href=#tail>Keep link</a><div id=tail></div><script>
var video=document.getElementById('video'),sourceAttr=video.getAttributeNode('src'),links=0;
document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'trusted video style';video.style.maxHeight='48px';if(video.getAttributeNode('src')!==sourceAttr)throw 'source identity';document.title='Video resized';};
document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted video link';e.preventDefault();links++;document.title='Video link '+links;};
</script></body></html>"#).unwrap();
    let mut app=App::new();let chrome=app.height-app.viewport_height();app.resize(640,360+chrome);app.set_javascript_enabled(true);app.open(&fixture.0.join("index.html"));app.wait_for_load();assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    let id=|a:&App,name:&str|(0..a.document.nodes.len()).find(|&n|a.document.attr(n,"id")==Some(name)).unwrap();
    let video=id(&app,"video");let run=id(&app,"run");let neighbor=id(&app,"neighbor");let link=id(&app,"link");
    assert_eq!(app.media.as_ref().unwrap().node,video);assert!(!app.embedded_video_snapshot().unwrap().playing);let frame=app.images[&video].clone();assert_eq!((frame.width,frame.height),(64,48));
    let signature=|a:&App|format!("{:?}|{:?}",a.page.border_rects,a.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
    for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}times.sort_unstable();println!("decoded-video App: median_us_per_3_reflows={} batches={times:?}",times[3]);
    let scene=|a:&App,w:i32,h:i32|{
        let actual=a.page.items.iter().find_map(|i|match i{crate::layout::PaintItem::Image{node,width,height,..}if *node==video=>Some((*width,*height)),_=>None});
        println!("decoded-video App observed content={actual:?} outer={:?}",a.page.border_rects[video]);assert_eq!(actual,Some((w,h)));
        let r=a.page.border_rects[video].unwrap();assert_eq!((r.x,r.y,r.width,r.height),(20,120,w+12,h+12));
        assert!(std::sync::Arc::ptr_eq(&a.images[&video],&frame));assert!(!a.embedded_video_snapshot().unwrap().playing);assert_eq!(a.page.link_node_at(310,125),Some(link));assert_eq!(a.page.link_node_at(380,125),None);
        let canvas=a.draw();let pixel=|x:i32,y:i32|canvas.pixels[(a.content_top()+y-a.scroll)as usize*canvas.width+x as usize]&0xffffff;
        assert_eq!(pixel(20,120),0x204060);assert_eq!(pixel(23,123),0x20a040);assert_eq!(pixel(20+w+12,120),0xffffff);
        let colors:std::collections::HashSet<_>=(0..h).flat_map(|dy|(0..w).map(move|dx|(dx,dy))).map(|(dx,dy)|pixel(26+dx,126+dy)).collect();assert!(colors.len()>8,"actual decoded frame must paint");
    };
    scene(&app,32,24);
    let click=|a:&mut App,n:usize|{let c=a.page.controls.iter().find(|c|c.node==n).unwrap();let(x,y)=(c.x+12,a.content_top()+c.y+12-a.scroll);a.pointer_down(x,y,false);a.pointer_up(x,y);};
    click(&mut app,neighbor);app.paste("video editor retained");let editor=|a:&App|{let c=&a.forms.controls[&neighbor];(c.value.text(),c.value.cursor,c.value.anchor,c.value.offset,c.dirty_value,c.owner)};let kept=editor(&app);
    click(&mut app,run);assert_eq!(app.document.title,"Video resized","{}",app.scripting.as_ref().unwrap().report());scene(&app,64,48);assert_eq!(editor(&app),kept);
    for(width,height)in[(560,440),(640,360)]{app.resize(width,height+chrome);assert_eq!(app.viewport_height(),height);app.set_scroll(30);assert_eq!(app.scroll,30);scene(&app,64,48);assert_eq!(editor(&app),kept);
        let y=app.content_top()+125-app.scroll;let(action,hit)=app.primary_anchor_down(310,y,false);assert!(matches!(action,PlatformAction::None));let hit=hit.unwrap();assert!(app.anchor_hit_valid(&hit,310,y,false,0));app.pointer_cancel();let mouse=crate::scripting::AnchorMouseInput{screen_x:310.0,screen_y:y as f64,..Default::default()};assert!(matches!(app.activate_anchor(hit,310,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));
    }
    assert_eq!(app.document.title,"Video link 2");assert_eq!(editor(&app),kept);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}
#[test]
fn calculated_font_size_actual_app_multiline_geometry_pixels_trusted_input_scroll_resize_and_measurement() {
    struct Fixture(PathBuf);impl Drop for Fixture {fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
    let fixture=Fixture(std::env::temp_dir().join(format!("chezcat-calculated-font-size-{}.html",std::process::id())));
    std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Calculated font ready</title><style>
html{font-size:20px}body{margin:0;padding:0;background:#ffffff;font-family:Geometry}
#run{position:absolute;left:20px;top:20px;width:180px;height:32px}
#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
.host{position:absolute;top:120px;width:140px;font-size:12px;line-height:1}
.host a{display:block;box-sizing:border-box;width:calc(25vw - 20px);padding:2px;border:1px solid #204060;background:#20a040;color:white;font-size:inherit}
#factor{left:20px;font-size:var(--leading)}#twin{left:180px;font-size:36px}#length{left:340px;font-size:calc(5vh + 6px)}
@media(max-width:600px){#twin{font-size:32px}}#twin.changed{font-size:54px}@media(min-height:400px){#twin.changed{font-size:58px}}
</style></head><body><button id=run type=button>Change leading</button><form><input id=neighbor name=neighbor value=seed></form><div id=factor class=host style="--leading:calc(5vw + 4px)"><a id=link href=#destination>AV<br>AV</a></div><div id=twin class=host><a id=literal href=#destination>AV<br>AV</a></div><div id=length class=host><a id=absolute href=#destination>AV<br>AV</a></div><div id=destination style="height:2000px"></div><script>
var links=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted leading link';e.preventDefault();links++;document.title='Leading link '+links;};
document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'trusted leading control';var x=document.getElementById('factor'),a=x.getAttributeNode('style');x.style.setProperty('--leading','calc(5vh + 36px)');document.getElementById('twin').className='host changed';if(x.getAttributeNode('style')!==a||a.ownerElement!==x)throw 'leading Attr identity';document.title='Leading changed';};
</script></body></html>"#).unwrap();
    let mut app=App::new();app.base_fonts.add("Geometry".into(),400,false,std::sync::Arc::new(crate::font::Font::parse(&crate::font::tests::fixture_font()).unwrap())).unwrap();app.fonts=app.base_fonts.clone();
    let chrome=app.height-app.viewport_height();app.resize(640,360+chrome);assert_eq!(app.viewport_height(),360);app.set_javascript_enabled(true);app.open(&fixture.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    let id=|a:&App,name:&str|(0..a.document.nodes.len()).find(|&n|a.document.attr(n,"id")==Some(name)).unwrap();
    let link=id(&app,"link");let literal=id(&app,"literal");let absolute=id(&app,"absolute");let run=id(&app,"run");let neighbor=id(&app,"neighbor");
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    let signature=|a:&App|format!("{:?}|{:?}",a.page.border_rects,a.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
    for _ in 0..7 {let start=std::time::Instant::now();for _ in 0..3 {app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}
    times.sort_unstable();println!("calculated-font-size App: median_us_per_3_reflows={} batches={times:?}",times[3]);
    println!("calculated-font-size observed factor={:?} twin={:?} length={:?}",app.page.border_rects[link],app.page.border_rects[literal],app.page.border_rects[absolute]);
    assert_eq!(app.page.border_rects[literal].unwrap().height,78,"Existing literal twin must establish the two-line fixture");
    let scene=|a:&mut App,height:i32,width:i32|{
        let r=a.page.border_rects[link].unwrap();let t=a.page.border_rects[literal].unwrap();
        assert_eq!((r.x,r.y,r.width,r.height),(20,120,width,height));assert_eq!((t.width,t.height),(width,height));
        assert_eq!(a.page.link_node_at(30,120+height-2),Some(link));assert_eq!(a.page.link_node_at(30,120+height),None);
        let canvas=a.draw();let crop=|x:i32|(0..height).flat_map(|dy|(0..width).map(move|dx|(dx,dy))).map(|(dx,dy)|canvas.pixels[(a.content_top()+120+dy-a.scroll)as usize*canvas.width+(x+dx)as usize]).collect::<Vec<_>>();
        let actual=crop(20);assert!(actual.iter().any(|p|p&0xffffff==0xffffff),"Actual text ink");assert_eq!(actual,crop(180));
        assert_eq!(canvas.pixels[(a.content_top()+120+height/2-a.scroll)as usize*canvas.width+(20+width-10)as usize]&0xffffff,0x20a040);
    };
    scene(&mut app,78,140);assert_eq!(app.page.border_rects[absolute].unwrap().height,54);
    app.resize(560,440+chrome);assert_eq!(app.viewport_height(),440);scene(&mut app,70,120);assert_eq!(app.page.border_rects[absolute].unwrap().height,62);
    app.resize(640,360+chrome);assert_eq!(app.viewport_height(),360);scene(&mut app,78,140);assert_eq!(app.page.border_rects[absolute].unwrap().height,54);
    let click=|a:&mut App,n:usize|{let c=a.page.controls.iter().find(|c|c.node==n).unwrap();let(x,y)=(c.x+12,a.content_top()+c.y+12-a.scroll);a.pointer_down(x,y,false);a.pointer_up(x,y);};
    click(&mut app,neighbor);app.paste("leading editor retained");let editor=|a:&App|{let c=&a.forms.controls[&neighbor];(c.value.text(),c.value.cursor,c.value.anchor,c.value.offset,c.dirty_value,c.owner)};let kept=editor(&app);
    click(&mut app,run);assert_eq!(app.document.title,"Leading changed","{}",app.scripting.as_ref().unwrap().report());scene(&mut app,114,140);assert_eq!(editor(&app),kept);
    for(width,height,box_width)in[(560,440,120),(640,360,140)] {
        app.resize(width,height+chrome);assert_eq!(app.viewport_height(),height);app.set_scroll(30);assert_eq!(app.scroll,30);scene(&mut app,if height==440{122}else{114},box_width);assert_eq!(app.page.border_rects[absolute].unwrap().height,if height==440{62}else{54});assert_eq!(editor(&app),kept);
        let y=app.content_top()+220-app.scroll;let(action,hit)=app.primary_anchor_down(30,y,false);assert!(matches!(action,PlatformAction::None));let hit=hit.expect("Visible native leading link");assert!(app.anchor_hit_valid(&hit,30,y,false,0));app.pointer_cancel();
        let mouse=crate::scripting::AnchorMouseInput{screen_x:30.0,screen_y:y as f64,..Default::default()};assert!(matches!(app.activate_anchor(hit,30,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));
    }
    assert_eq!(app.document.title,"Leading link 2");assert_eq!(editor(&app),kept);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}


#[test]
fn calculated_font_size_native_font_query_keeps_balanced_typed_size_grammar() {
    for source in ["italic 700 calc(1rem + 4px)/1 Geometry", "calc((20px + 4px)/2) Geometry", "5vw Geometry"] {
        let (families,_,_)=crate::css::font_check_query(source).expect(source);
        assert_eq!(families,["Geometry"],"{source}");
    }
    for source in ["calc(1 + 1) Geometry","calc(1px + 1em Geometry","calc(1px / 0) Geometry","12 px Geometry","initial Geometry"] {
        assert!(crate::css::font_check_query(source).is_none(),"{source}");
    }
}

#[test]
fn predefined_marker_actual_app_pixels_native_styles_input_links_scroll_resize_and_measurement() {
    struct Fixture(PathBuf);impl Drop for Fixture {fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
    let fixture=Fixture(std::env::temp_dir().join(format!("chezcat-predefined-markers-{}.html",std::process::id())));
    std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Markers ready</title><style>
html,body{margin:0;padding:0;background:white;font-size:16px}
#run{position:absolute;left:20px;top:20px;width:180px;height:32px}#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
ul{position:absolute;left:40px;top:110px;width:50vw;padding:0;margin:0}li{margin:0;padding:0;line-height:24px}li a{color:inherit}
</style></head><body><button id=run type=button>Change markers</button><form><input id=neighbor name=neighbor value=seed></form><ul><li id=disc style="list-style-type:disc;color:#a02030"><a id=link href=#destination>First</a></li><li id=circle style="--Marker:circle;list-style-type:var(--Marker);color:#208040">Second</li><li id=square style="list-style-type:square;color:#2040a0">Third</li></ul><div id=destination style="height:2000px"></div><script>
var links=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted marker link';e.preventDefault();links++;document.title='Marker link '+links;};
document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'trusted marker control';var d=document.getElementById('disc'),a=d.getAttributeNode('style');d.style.listStyleType='circle';document.getElementById('circle').style.setProperty('--Marker','square');document.getElementById('square').style.setProperty('list-style-type','disc');if(d.getAttributeNode('style')!==a||a.ownerElement!==d)throw 'marker Attr identity';document.title='Markers changed';};
</script></body></html>"#).unwrap();
    let mut app=App::new();let chrome=app.height-app.viewport_height();app.resize(640,360+chrome);app.set_javascript_enabled(true);app.open(&fixture.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    let id=|a:&App,name:&str|(0..a.document.nodes.len()).find(|&n|a.document.attr(n,"id")==Some(name)).unwrap();
    let nodes=[id(&app,"disc"),id(&app,"circle"),id(&app,"square")];let link=id(&app,"link");let run=id(&app,"run");let neighbor=id(&app,"neighbor");
    let signature=|a:&App|format!("{:?}|{:?}",a.page.border_rects,a.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
    for _ in 0..7 {let start=std::time::Instant::now();for _ in 0..3 {app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}
    times.sort_unstable();println!("predefined-marker App: median_us_per_3_reflows={} batches={times:?}",times[3]);
    println!("predefined-marker observed symbols={:?}",nodes.map(|n|app.page.runs.iter().find(|r|r.node==n&&r.link.is_none()).unwrap().text.clone()));
    let scene=|a:&mut App,changed:bool|{
        let symbols=if changed{['\u{25e6}','\u{25aa}','\u{2022}']}else{['\u{2022}','\u{25e6}','\u{25aa}']};
        let expected=[[0,0,0b00100,0b01110,0b00100,0,0],[0,0,0b00100,0b01010,0b00100,0,0],[0,0,0b01110,0b01110,0b01110,0,0]];
        for (i,n) in nodes.iter().enumerate() {
            let r=a.page.runs.iter().find(|r|r.node==*n&&r.link.is_none()).unwrap().clone();assert_eq!(r.text,symbols[i].to_string());assert!(r.shaped.is_none(),"Original bitmap application");assert_eq!(r.scale,2);
            let rows=expected[if changed{(i+1)%3}else{i}];let canvas=a.draw();
            for y in 0..7 {for x in 0..5 {let actual=canvas.pixels[(a.content_top()+r.y+y*r.scale-a.scroll)as usize*canvas.width+(r.x+x*r.scale)as usize]&0xffffff;let ink=rows[y as usize]&(1<<(4-x))!=0;assert_eq!(actual,if ink{r.color}else{0xffffff},"marker{i} cell{x},{y}");}}
            assert_eq!(a.page.link_node_at(r.x+1,r.y+1),None);
        }
        let r=a.page.runs.iter().find(|r|r.text=="First").unwrap();assert_eq!(a.page.link_node_at(r.x+1,r.y+1),Some(link));
    };
    scene(&mut app,false);app.resize(560,440+chrome);scene(&mut app,false);app.resize(640,360+chrome);scene(&mut app,false);
    let click=|a:&mut App,n:usize|{let c=a.page.controls.iter().find(|c|c.node==n).unwrap();let(x,y)=(c.x+12,a.content_top()+c.y+12-a.scroll);a.pointer_down(x,y,false);a.pointer_up(x,y);};
    click(&mut app,neighbor);app.paste("marker editor retained");let editor=|a:&App|{let c=&a.forms.controls[&neighbor];(c.value.text(),c.value.cursor,c.value.anchor,c.value.offset,c.dirty_value,c.owner)};let kept=editor(&app);
    click(&mut app,run);assert_eq!(app.document.title,"Markers changed","{}",app.scripting.as_ref().unwrap().report());scene(&mut app,true);assert_eq!(editor(&app),kept);
    for(width,height)in[(560,440),(640,360)] {
        app.resize(width,height+chrome);app.set_scroll(30);assert_eq!(app.scroll,30);scene(&mut app,true);assert_eq!(editor(&app),kept);
        let r=app.page.runs.iter().find(|r|r.text=="First").unwrap();let(x,y)=(r.x+1,app.content_top()+r.y+1-app.scroll);let(action,hit)=app.primary_anchor_down(x,y,false);assert!(matches!(action,PlatformAction::None));let hit=hit.expect("Native list link");assert!(app.anchor_hit_valid(&hit,x,y,false,0));app.pointer_cancel();let mouse=crate::scripting::AnchorMouseInput{screen_x:x as f64,screen_y:y as f64,..Default::default()};assert!(matches!(app.activate_anchor(hit,x,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));
    }
    assert_eq!(app.document.title,"Marker link 2");assert_eq!(editor(&app),kept);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}

#[test]
fn computed_list_item_actual_app_pixels_native_display_input_links_scroll_resize_and_measurement() {
    struct Fixture(PathBuf);impl Drop for Fixture {fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
    let fixture=Fixture(std::env::temp_dir().join(format!("chezcat-computed-list-items-{}.html",std::process::id())));
    std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Markers ready</title><style>
html,body{margin:0;padding:0;background:white;font-size:16px}
#run{position:absolute;left:20px;top:20px;width:180px;height:32px}#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
ul{position:absolute;left:40px;top:110px;width:50vw;padding:0;margin:0}li,#disc{margin:0;padding:0;line-height:24px}a{color:inherit}
</style></head><body><button id=run type=button>Change markers</button><form><input id=neighbor name=neighbor value=seed></form><ul><div id=disc style="display:list-item;list-style-type:circle;color:#a02030"><a id=link href=#destination>First</a></div><li id=circle style="display:block;list-style-type:disc;color:#208040">Second</li><li id=square style="list-style-type:square;color:#2040a0">Third</li></ul><div id=destination style="height:2000px"></div><script>
var links=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted marker link';e.preventDefault();links++;document.title='Marker link '+links;};
document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'trusted marker control';var d=document.getElementById('disc'),a=d.getAttributeNode('style');d.style.display='block';document.getElementById('circle').style.setProperty('display','list-item');if(d.getAttributeNode('style')!==a||a.ownerElement!==d)throw 'marker Attr identity';document.title='Markers changed';};
</script></body></html>"#).unwrap();
    let mut app=App::new();let chrome=app.height-app.viewport_height();app.resize(640,360+chrome);app.set_javascript_enabled(true);app.open(&fixture.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    let id=|a:&App,name:&str|(0..a.document.nodes.len()).find(|&n|a.document.attr(n,"id")==Some(name)).unwrap();
    let nodes=[id(&app,"disc"),id(&app,"circle"),id(&app,"square")];let link=id(&app,"link");let run=id(&app,"run");let neighbor=id(&app,"neighbor");
    let signature=|a:&App|format!("{:?}|{:?}",a.page.border_rects,a.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
    for _ in 0..7 {let start=std::time::Instant::now();for _ in 0..3 {app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}
    times.sort_unstable();println!("computed-list-item App: median_us_per_3_reflows={} batches={times:?}",times[3]);
    println!("computed-list-item observed symbols={:?}",nodes.map(|n|app.page.runs.iter().filter(|r|r.node==n&&r.link.is_none()).map(|r|r.text.clone()).collect::<Vec<_>>()));
    let scene=|a:&mut App,changed:bool|{
        let symbols=if changed{[None,Some('\u{2022}'),Some('\u{25aa}')]}else{[Some('\u{25e6}'),None,Some('\u{25aa}')]};
        let expected=[[0,0,0b00100,0b01110,0b00100,0,0],[0,0,0b00100,0b01010,0b00100,0,0],[0,0,0b01110,0b01110,0b01110,0,0]];
        for (i,n) in nodes.iter().enumerate() {
            let run=a.page.runs.iter().find(|r|r.node==*n&&r.link.is_none());
            let Some(symbol)=symbols[i] else {assert!(run.is_none(),"Non-list-item has no marker");continue;};
            let r=run.expect("Computed list-item marker");assert_eq!(r.text,symbol.to_string());assert!(r.shaped.is_none(),"Original bitmap application");assert_eq!(r.scale,2);
            let rows=expected[match symbol {'\u{2022}'=>0,'\u{25e6}'=>1,'\u{25aa}'=>2,_=>unreachable!()}];let canvas=a.draw();
            for y in 0..7 {for x in 0..5 {let actual=canvas.pixels[(a.content_top()+r.y+y*r.scale-a.scroll)as usize*canvas.width+(r.x+x*r.scale)as usize]&0xffffff;let ink=rows[y as usize]&(1<<(4-x))!=0;assert_eq!(actual,if ink{r.color}else{0xffffff},"marker{i} cell{x},{y}");}}
            assert_eq!(a.page.link_node_at(r.x+1,r.y+1),None);
        }
        let r=a.page.runs.iter().find(|r|r.text=="First").unwrap();assert_eq!(a.page.link_node_at(r.x+1,r.y+1),Some(link));
    };
    scene(&mut app,false);app.resize(560,440+chrome);scene(&mut app,false);app.resize(640,360+chrome);scene(&mut app,false);
    let click=|a:&mut App,n:usize|{let c=a.page.controls.iter().find(|c|c.node==n).unwrap();let(x,y)=(c.x+12,a.content_top()+c.y+12-a.scroll);a.pointer_down(x,y,false);a.pointer_up(x,y);};
    click(&mut app,neighbor);app.paste("marker editor retained");let editor=|a:&App|{let c=&a.forms.controls[&neighbor];(c.value.text(),c.value.cursor,c.value.anchor,c.value.offset,c.dirty_value,c.owner)};let kept=editor(&app);
    click(&mut app,run);assert_eq!(app.document.title,"Markers changed","{}",app.scripting.as_ref().unwrap().report());scene(&mut app,true);assert_eq!(editor(&app),kept);
    for(width,height)in[(560,440),(640,360)] {
        app.resize(width,height+chrome);app.set_scroll(30);assert_eq!(app.scroll,30);scene(&mut app,true);assert_eq!(editor(&app),kept);
        let r=app.page.runs.iter().find(|r|r.text=="First").unwrap();let(x,y)=(r.x+1,app.content_top()+r.y+1-app.scroll);let(action,hit)=app.primary_anchor_down(x,y,false);assert!(matches!(action,PlatformAction::None));let hit=hit.expect("Native list link");assert!(app.anchor_hit_valid(&hit,x,y,false,0));app.pointer_cancel();let mouse=crate::scripting::AnchorMouseInput{screen_x:x as f64,screen_y:y as f64,..Default::default()};assert!(matches!(app.activate_anchor(hit,x,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));
    }
    assert_eq!(app.document.title,"Marker link 2");assert_eq!(editor(&app),kept);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}

#[test]
fn numbered_marker_actual_app_pixels_native_styles_input_links_scroll_resize_and_measurement() {
    struct Fixture(PathBuf);impl Drop for Fixture {fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
    let fixture=Fixture(std::env::temp_dir().join(format!("chezcat-numbered-markers-{}.html",std::process::id())));
    std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Markers ready</title><style>
html,body{margin:0;padding:0;background:white;font-size:16px}
#run{position:absolute;left:20px;top:20px;width:180px;height:32px}#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
ol{position:absolute;left:80px;top:110px;width:50vw;padding:0;margin:0}li{margin:0;padding:0;line-height:24px}li a{color:inherit}
</style></head><body><button id=run type=button>Change markers</button><form><input id=neighbor name=neighbor value=seed></form><ol><li id=disc value=1 style="list-style-type:lower-alpha;color:#a02030"><a id=link href=#destination>First</a></li><li id=circle value=4 style="--Marker:lower-roman;list-style-type:var(--Marker);color:#208040">Second</li><li id=square value=1 style="list-style-type:decimal-leading-zero;color:#2040a0">Third</li></ol><div id=destination style="height:2000px"></div><script>
var links=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted marker link';e.preventDefault();links++;document.title='Marker link '+links;};
document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'trusted marker control';var d=document.getElementById('disc'),a=d.getAttributeNode('style');var probe=document.createElement('li');for(var style of ['decimal-leading-zero','lower-alpha','lower-latin','upper-alpha','upper-latin','lower-roman','upper-roman']){probe.style.setProperty('list-style-type',style,'important');if(probe.style.listStyleType!==style||probe.style.getPropertyValue('list-style-type')!==style||probe.style.getPropertyPriority('list-style-type')!=='important')throw 'numbered native CSSOM';}d.style.listStyleType='upper-alpha';document.getElementById('circle').style.setProperty('--Marker','upper-roman');document.getElementById('square').style.setProperty('list-style-type','decimal');if(d.getAttributeNode('style')!==a||a.ownerElement!==d)throw 'marker Attr identity';document.title='Markers changed';};
</script></body></html>"#).unwrap();
    let mut app=App::new();let chrome=app.height-app.viewport_height();app.resize(640,360+chrome);app.set_javascript_enabled(true);app.open(&fixture.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    let id=|a:&App,name:&str|(0..a.document.nodes.len()).find(|&n|a.document.attr(n,"id")==Some(name)).unwrap();
    let nodes=[id(&app,"disc"),id(&app,"circle"),id(&app,"square")];let link=id(&app,"link");let run=id(&app,"run");let neighbor=id(&app,"neighbor");
    let signature=|a:&App|format!("{:?}|{:?}",a.page.border_rects,a.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
    for _ in 0..7 {let start=std::time::Instant::now();for _ in 0..3 {app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}
    times.sort_unstable();println!("numbered-marker App: median_us_per_3_reflows={} batches={times:?}",times[3]);
    println!("numbered-marker observed symbols={:?}",nodes.map(|n|app.page.runs.iter().find(|r|r.node==n&&r.link.is_none()).unwrap().text.clone()));
    let scene=|a:&mut App,changed:bool|{
        let symbols=if changed{["A.","IV.","1."]}else{["a.","iv.","01."]};
        let expected=|ch|match ch {'a'=>[0,0,14,1,15,17,15],'A'=>[14,17,17,31,17,17,17],'i'=>[4,0,12,4,4,4,14],'I'=>[14,4,4,4,4,4,14],'v'=>[0,0,17,17,17,10,4],'V'=>[17,17,17,17,17,10,4],'0'=>[14,17,19,21,25,17,14],'1'=>[4,12,4,4,4,4,14],'.'=>[0,0,0,0,0,6,6],_=>unreachable!()};
        for (i,n) in nodes.iter().enumerate() {
            let r=a.page.runs.iter().find(|r|r.node==*n&&r.link.is_none()).unwrap().clone();assert_eq!(r.text,symbols[i].to_string());assert!(r.shaped.is_none(),"Original bitmap application");assert_eq!(r.scale,2);
            let canvas=a.draw();
            for (cell,ch) in symbols[i].chars().enumerate(){let rows=expected(ch);
            for y in 0..7 {for x in 0..5 {let actual=canvas.pixels[(a.content_top()+r.y+y*r.scale-a.scroll)as usize*canvas.width+(r.x+(cell as i32*6+x)*r.scale)as usize]&0xffffff;let ink=rows[y as usize]&(1<<(4-x))!=0;assert_eq!(actual,if ink{r.color}else{0xffffff},"marker{i} cell{x},{y}");}}
            }
            assert_eq!(a.page.link_node_at(r.x+1,r.y+1),None);
        }
        let r=a.page.runs.iter().find(|r|r.text=="First").unwrap();assert_eq!(a.page.link_node_at(r.x+1,r.y+1),Some(link));
    };
    scene(&mut app,false);app.resize(560,440+chrome);scene(&mut app,false);app.resize(640,360+chrome);scene(&mut app,false);
    let click=|a:&mut App,n:usize|{let c=a.page.controls.iter().find(|c|c.node==n).unwrap();let(x,y)=(c.x+12,a.content_top()+c.y+12-a.scroll);a.pointer_down(x,y,false);a.pointer_up(x,y);};
    click(&mut app,neighbor);app.paste("marker editor retained");let editor=|a:&App|{let c=&a.forms.controls[&neighbor];(c.value.text(),c.value.cursor,c.value.anchor,c.value.offset,c.dirty_value,c.owner)};let kept=editor(&app);
    click(&mut app,run);assert_eq!(app.document.title,"Markers changed","{}",app.scripting.as_ref().unwrap().report());scene(&mut app,true);assert_eq!(editor(&app),kept);
    for(width,height)in[(560,440),(640,360)] {
        app.resize(width,height+chrome);app.set_scroll(30);assert_eq!(app.scroll,30);scene(&mut app,true);assert_eq!(editor(&app),kept);
        let r=app.page.runs.iter().find(|r|r.text=="First").unwrap();let(x,y)=(r.x+1,app.content_top()+r.y+1-app.scroll);let(action,hit)=app.primary_anchor_down(x,y,false);assert!(matches!(action,PlatformAction::None));let hit=hit.expect("Native list link");assert!(app.anchor_hit_valid(&hit,x,y,false,0));app.pointer_cancel();let mouse=crate::scripting::AnchorMouseInput{screen_x:x as f64,screen_y:y as f64,..Default::default()};assert!(matches!(app.activate_anchor(hit,x,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));
    }
    assert_eq!(app.document.title,"Marker link 2");assert_eq!(editor(&app),kept);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}

#[test]
fn text_indent_actual_app_pixels_native_styles_input_links_scroll_resize_and_measurement() {
 struct Fixture(PathBuf);impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
 let fixture=Fixture(std::env::temp_dir().join(format!("chezcat-text-indent-{}.html",std::process::id())));
 std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Indent ready</title><style>
 html,body{margin:0;padding:0;background:white;font-size:16px}
 #run{position:absolute;left:20px;top:20px;width:180px;height:32px}#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
 #article{position:absolute;left:80px;top:110px;width:50vw}p{margin:0;padding:0;line-height:24px;color:#a02030}
 </style></head><body><button id=run type=button>Change indent</button><form><input id=neighbor name=neighbor value=seed></form><div id=article><p id=paragraph style="text-indent:10%"><a id=link href=#destination style="color:inherit">AAA</a></p><p id=hanging style="text-indent:24px hanging"><span id=h1>BBB</span><br><span id=h2>CCC</span></p><p id=forced style="--Indent:16px;text-indent:var(--Indent) each-line"><span id=f1>DDD</span><br><span id=f2>EEE</span></p></div><div id=destination style="height:2000px"></div><script>
 var links=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted indent link';e.preventDefault();links++;document.title='Indent link '+links;};
 document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'trusted indent control';var d=document.getElementById('paragraph'),a=d.getAttributeNode('style');d.style.setProperty('text-indent','20%','important');if(d.style.textIndent!=='20%'||d.style.getPropertyPriority('text-indent')!=='important')throw 'indent CSSOM';d.style.textIndent='auto';if(d.style.textIndent!=='20%')throw 'invalid indent';document.getElementById('hanging').style.textIndent='12px each-line';document.getElementById('forced').style.setProperty('--Indent','-8px');if(d.getAttributeNode('style')!==a||a.ownerElement!==d)throw 'indent Attr identity';document.title='Indent changed';};
 </script></body></html>"#).unwrap();
 let mut app=App::new();let chrome=app.height-app.viewport_height();app.resize(640,360+chrome);app.set_javascript_enabled(true);app.open(&fixture.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
 let id=|a:&App,name:&str|(0..a.document.nodes.len()).find(|&n|a.document.attr(n,"id")==Some(name)).unwrap();let link=id(&app,"link");let neighbor=id(&app,"neighbor");let button=id(&app,"run");let nodes=["link","h1","h2","f1","f2"].map(|name|id(&app,name));
 let signature=|a:&App|format!("{:?}|{:?}",a.page.border_rects,a.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
 for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}times.sort_unstable();println!("text-indent App: median_us_per_3_reflows={} batches={times:?}",times[3]);
 println!("text-indent observed x={:?}",nodes.map(|n|app.page.runs.iter().find(|r|app.document.nodes[n].children.contains(&r.node)&&!r.text.is_empty()).unwrap().x));
 let scene=|a:&mut App,changed:bool|{let percent=if changed{20}else{10};let first=80+((a.width as f32*0.5)*percent as f32/100.0).round()as i32;let xs=if changed{[first,92,92,72,72]}else{[first,80,104,96,96]};for(i,n)in nodes.iter().enumerate(){let r=a.page.runs.iter().find(|r|a.document.nodes[*n].children.contains(&r.node)&&!r.text.is_empty()).unwrap();assert_eq!(r.x,xs[i],"App indent {i}");}
  let r=a.page.runs.iter().find(|r|a.document.nodes[link].children.contains(&r.node)&&!r.text.is_empty()).unwrap().clone();assert_eq!(r.text,"AAA");assert!(r.shaped.is_none());assert_eq!(r.scale,2);assert_eq!(a.page.link_node_at(r.x+1,r.y+1),Some(link));let canvas=a.draw();let rows=[14,17,17,31,17,17,17];for cell in 0..3{for y in 0..7{for x in 0..5{let actual=canvas.pixels[(a.content_top()+r.y+y*r.scale-a.scroll)as usize*canvas.width+(r.x+(cell*6+x)*r.scale)as usize]&0xffffff;assert_eq!(actual,if rows[y as usize]&(1<<(4-x))!=0{0xa02030}else{0xffffff},"indent glyph {cell}/{x}/{y}");}}}
 };
 scene(&mut app,false);app.resize(560,440+chrome);scene(&mut app,false);app.resize(640,360+chrome);scene(&mut app,false);
 let click=|a:&mut App,n:usize|{let c=a.page.controls.iter().find(|c|c.node==n).unwrap();let(x,y)=(c.x+12,a.content_top()+c.y+12-a.scroll);a.pointer_down(x,y,false);a.pointer_up(x,y);};
 click(&mut app,neighbor);app.paste("indent editor retained");let editor=|a:&App|{let c=&a.forms.controls[&neighbor];(c.value.text(),c.value.cursor,c.value.anchor,c.value.offset,c.dirty_value,c.owner)};let kept=editor(&app);click(&mut app,button);assert_eq!(app.document.title,"Indent changed","{}",app.scripting.as_ref().unwrap().report());scene(&mut app,true);assert_eq!(editor(&app),kept);
 for(width,height)in[(560,440),(640,360)]{app.resize(width,height+chrome);app.set_scroll(30);assert_eq!(app.scroll,30);scene(&mut app,true);assert_eq!(editor(&app),kept);let r=app.page.runs.iter().find(|r|app.document.nodes[link].children.contains(&r.node)&&!r.text.is_empty()).unwrap();let(x,y)=(r.x+1,app.content_top()+r.y+1-app.scroll);let(action,hit)=app.primary_anchor_down(x,y,false);assert!(matches!(action,PlatformAction::None));let hit=hit.unwrap();assert!(app.anchor_hit_valid(&hit,x,y,false,0));app.pointer_cancel();let mouse=crate::scripting::AnchorMouseInput{screen_x:x as f64,screen_y:y as f64,..Default::default()};assert!(matches!(app.activate_anchor(hit,x,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));}
 assert_eq!(app.document.title,"Indent link 2");assert_eq!(editor(&app),kept);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}

#[test]
fn anonymous_indent_actual_app_pixels_native_styles_input_links_scroll_resize_and_measurement(){
 struct Fixture(PathBuf);impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
 let fixture=Fixture(std::env::temp_dir().join(format!("chezcat-anonymous-indent-{}.html",std::process::id())));
 std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Anonymous ready</title><style>
 html,body{margin:0;padding:0;background:white;font-size:16px}
 #run{position:absolute;left:20px;top:20px;width:180px;height:32px}#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
 #flex,#grid,#plain{position:absolute;left:80px;width:50vw;margin:0;padding:0;line-height:24px;color:#a02030}
 #flex{top:110px}#grid{top:170px}#plain{top:230px}#link{position:absolute;left:440px;top:110px}
 </style></head><body><button id=run type=button>Change indent</button><form><input id=neighbor name=neighbor value=seed></form><div id=flex style="display:flex;flex-direction:column;text-indent:10%">AAA</div><div id=grid style="display:grid;grid-template-columns:1fr;text-indent:10%">AAA</div><p id=plain style="text-indent:10%">AAA</p><a id=link href=#destination>ZZZ</a><div id=destination style="height:2000px"></div><script>
 var links=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted anonymous link';e.preventDefault();links++;document.title='Anonymous link '+links;};
 document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'trusted anonymous control';for(var id of ['flex','grid','plain']){var d=document.getElementById(id),a=d.getAttributeNode('style');d.style.setProperty('text-indent','20%','important');if(d.style.textIndent!=='20%'||d.style.getPropertyPriority('text-indent')!=='important')throw 'anonymous CSSOM';d.style.textIndent='auto';if(d.style.textIndent!=='20%'||d.getAttributeNode('style')!==a||a.ownerElement!==d)throw 'anonymous invalid/Attr';}document.title='Anonymous changed';};
 </script></body></html>"#).unwrap();
 let mut app=App::new();let chrome=app.height-app.viewport_height();app.resize(640,360+chrome);app.set_javascript_enabled(true);app.open(&fixture.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
 let id=|a:&App,name:&str|(0..a.document.nodes.len()).find(|&n|a.document.attr(n,"id")==Some(name)).unwrap();let link=id(&app,"link");let neighbor=id(&app,"neighbor");let button=id(&app,"run");let nodes=["flex","grid","plain"].map(|name|id(&app,name));
 let signature=|a:&App|format!("{:?}|{:?}",a.page.border_rects,a.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
 for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}times.sort_unstable();println!("anonymous-indent App: median_us_per_3_reflows={} batches={times:?}",times[3]);
 println!("anonymous-indent observed x={:?}",nodes.map(|n|app.page.runs.iter().find(|r|app.document.nodes[n].children.contains(&r.node)&&r.text=="AAA").unwrap().x));
 let scene=|a:&mut App,changed:bool|{
  let percent=if changed{20}else{10};let expected=80+((a.width as f32*0.5)*percent as f32/100.0).round()as i32;let canvas=a.draw();let rows=[14,17,17,31,17,17,17];
  for n in nodes{let r=a.page.runs.iter().find(|r|a.document.nodes[n].children.contains(&r.node)&&r.text=="AAA").unwrap();assert_eq!(r.x,expected,"anonymous App node{n}");assert!(r.shaped.is_none());assert_eq!(r.scale,2);
   for cell in 0..3{for y in 0..7{for x in 0..5{let actual=canvas.pixels[(a.content_top()+r.y+y*r.scale-a.scroll)as usize*canvas.width+(r.x+(cell*6+x)*r.scale)as usize]&0xffffff;assert_eq!(actual,if rows[y as usize]&(1<<(4-x))!=0{0xa02030}else{0xffffff},"anonymous glyph{n}/{cell}/{x}/{y}");}}}
  }
 };
 scene(&mut app,false);app.resize(560,440+chrome);scene(&mut app,false);app.resize(640,360+chrome);scene(&mut app,false);
 let click=|a:&mut App,n:usize|{let c=a.page.controls.iter().find(|c|c.node==n).unwrap();let(x,y)=(c.x+12,a.content_top()+c.y+12-a.scroll);a.pointer_down(x,y,false);a.pointer_up(x,y);};
 click(&mut app,neighbor);app.paste("anonymous editor retained");let editor=|a:&App|{let c=&a.forms.controls[&neighbor];(c.value.text(),c.value.cursor,c.value.anchor,c.value.offset,c.dirty_value,c.owner)};let kept=editor(&app);click(&mut app,button);assert_eq!(app.document.title,"Anonymous changed","{}",app.scripting.as_ref().unwrap().report());scene(&mut app,true);assert_eq!(editor(&app),kept);
 for(width,height)in[(560,440),(640,360)]{app.resize(width,height+chrome);app.set_scroll(30);assert_eq!(app.scroll,30);scene(&mut app,true);assert_eq!(editor(&app),kept);let r=app.page.runs.iter().find(|r|app.document.nodes[link].children.contains(&r.node)&&!r.text.is_empty()).unwrap();let(x,y)=(r.x+1,app.content_top()+r.y+1-app.scroll);assert_eq!(app.page.link_node_at(r.x+1,r.y+1),Some(link));let(action,hit)=app.primary_anchor_down(x,y,false);assert!(matches!(action,PlatformAction::None));let hit=hit.unwrap();assert!(app.anchor_hit_valid(&hit,x,y,false,0));app.pointer_cancel();let mouse=crate::scripting::AnchorMouseInput{screen_x:x as f64,screen_y:y as f64,..Default::default()};assert!(matches!(app.activate_anchor(hit,x,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));}
 assert_eq!(app.document.title,"Anonymous link 2");assert_eq!(editor(&app),kept);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}

#[test]
fn word_spacing_actual_app_pixels_native_styles_input_links_scroll_resize_and_measurement(){
 struct Fixture(PathBuf);impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
 let fixture=Fixture(std::env::temp_dir().join(format!("chezcat-word-spacing-{}.html",std::process::id())));
 std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Spacing ready</title><style>
 html,body{margin:0;padding:0;background:white;font-size:16px}
 #run{position:absolute;left:20px;top:20px;width:180px;height:32px}#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
 #first,#wrapped,#plain{position:absolute;left:80px;width:50vw;margin:0;padding:0;line-height:24px;color:#a02030}
 #first{top:110px}#wrapped{top:170px;width:25vw}#plain{top:250px}#link{position:absolute;left:440px;top:110px}
 </style></head><body><button id=run type=button>Change spacing</button><form><input id=neighbor name=neighbor value=seed></form><p id=first style="word-spacing:8px">AAA AAA AAA</p><p id=wrapped style="word-spacing:8px">AAA AAA AAA</p><p id=plain style="word-spacing:normal">AAA AAA AAA</p><a id=link href=#destination>ZZZ</a><div id=destination style="height:2000px"></div><script>
 var links=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted spacing link';e.preventDefault();links++;document.title='Spacing link '+links;};
 document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'trusted spacing control';for(var id of ['first','wrapped']){var d=document.getElementById(id),a=d.getAttributeNode('style');d.style.setProperty('word-spacing','12px','important');if(d.style.wordSpacing!=='12px'||d.style.getPropertyPriority('word-spacing')!=='important')throw 'spacing CSSOM';d.style.wordSpacing='10%';if(d.style.wordSpacing!=='12px'||d.getAttributeNode('style')!==a||a.ownerElement!==d)throw 'spacing invalid/Attr';}document.title='Spacing changed';};
 </script></body></html>"#).unwrap();
 let mut app=App::new();let chrome=app.height-app.viewport_height();app.resize(640,360+chrome);app.set_javascript_enabled(true);app.open(&fixture.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
 let id=|a:&App,name:&str|(0..a.document.nodes.len()).find(|&n|a.document.attr(n,"id")==Some(name)).unwrap();let link=id(&app,"link");let neighbor=id(&app,"neighbor");let button=id(&app,"run");let nodes=["first","wrapped","plain"].map(|name|id(&app,name));
 let signature=|a:&App|format!("{:?}|{:?}",a.page.border_rects,a.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
 for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}times.sort_unstable();println!("word-spacing App: median_us_per_3_reflows={} batches={times:?}",times[3]);
 println!("word-spacing observed second_x={:?}",nodes.map(|n|app.page.runs.iter().filter(|r|app.document.nodes[n].children.contains(&r.node)&&r.text=="AAA").nth(1).unwrap().x));
 let scene=|a:&mut App,changed:bool|{
  let extra=if changed{12}else{8};let canvas=a.draw();let rows=[14,17,17,31,17,17,17];
  for(i,n)in nodes.iter().enumerate(){let runs:Vec<_>=a.page.runs.iter().filter(|r|a.document.nodes[*n].children.contains(&r.node)&&r.text=="AAA").collect();assert_eq!(runs.len(),3);
   let gap=12+if i==2{0}else{extra};let wrap=i==1&&(a.width as f32*0.25)<(108+2*gap)as f32;
   for(k,r)in runs.iter().enumerate(){let x=if wrap&&k==2{80}else{80+k as i32*(36+gap)};let dy=if wrap&&k==2{24}else{0};assert_eq!((r.x,r.y-runs[0].y),(x,dy),"spacing App {i}/{k}");assert!(r.shaped.is_none());assert_eq!(r.scale,2);
    for cell in 0..3{for y in 0..7{for x in 0..5{let actual=canvas.pixels[(a.content_top()+r.y+y*r.scale-a.scroll)as usize*canvas.width+(r.x+(cell*6+x)*r.scale)as usize]&0xffffff;assert_eq!(actual,if rows[y as usize]&(1<<(4-x))!=0{0xa02030}else{0xffffff},"spacing glyph{i}/{k}/{cell}/{x}/{y}");}}}
   }
  }
 };
 scene(&mut app,false);app.resize(560,440+chrome);scene(&mut app,false);app.resize(640,360+chrome);scene(&mut app,false);
 let click=|a:&mut App,n:usize|{let c=a.page.controls.iter().find(|c|c.node==n).unwrap();let(x,y)=(c.x+12,a.content_top()+c.y+12-a.scroll);a.pointer_down(x,y,false);a.pointer_up(x,y);};
 click(&mut app,neighbor);app.paste("spacing editor retained");let editor=|a:&App|{let c=&a.forms.controls[&neighbor];(c.value.text(),c.value.cursor,c.value.anchor,c.value.offset,c.dirty_value,c.owner)};let kept=editor(&app);click(&mut app,button);assert_eq!(app.document.title,"Spacing changed","{}",app.scripting.as_ref().unwrap().report());scene(&mut app,true);assert_eq!(editor(&app),kept);
 for(width,height)in[(560,440),(640,360)]{app.resize(width,height+chrome);app.set_scroll(30);assert_eq!(app.scroll,30);scene(&mut app,true);assert_eq!(editor(&app),kept);let r=app.page.runs.iter().find(|r|app.document.nodes[link].children.contains(&r.node)&&!r.text.is_empty()).unwrap();let(x,y)=(r.x+1,app.content_top()+r.y+1-app.scroll);assert_eq!(app.page.link_node_at(r.x+1,r.y+1),Some(link));let(action,hit)=app.primary_anchor_down(x,y,false);assert!(matches!(action,PlatformAction::None));let hit=hit.unwrap();assert!(app.anchor_hit_valid(&hit,x,y,false,0));app.pointer_cancel();let mouse=crate::scripting::AnchorMouseInput{screen_x:x as f64,screen_y:y as f64,..Default::default()};assert!(matches!(app.activate_anchor(hit,x,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));}
 assert_eq!(app.document.title,"Spacing link 2");assert_eq!(editor(&app),kept);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}

#[test]
fn preserved_spacing_actual_app_pixels_native_styles_input_links_scroll_resize_and_measurement(){
 struct Fixture(PathBuf);impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
 let fixture=Fixture(std::env::temp_dir().join(format!("chezcat-preserved-spacing-{}.html",std::process::id())));
 std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Spacing ready</title><style>
 html,body{margin:0;padding:0;background:white;font-size:16px}
 #run{position:absolute;left:20px;top:20px;width:180px;height:32px}#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
 #first,#wrapped,#plain{position:absolute;left:80px;width:50vw;margin:0;padding:0;line-height:24px;color:#a02030;white-space:pre}
 #first{top:110px}#wrapped{top:170px;width:29vw;white-space:pre-wrap}#plain{top:250px}#link{position:absolute;left:440px;top:110px}
 </style></head><body><button id=run type=button>Change spacing</button><form><input id=neighbor name=neighbor value=seed></form><p id=first style="word-spacing:8px">AAA  AAA AAA</p><p id=wrapped style="word-spacing:8px">AAA  AAA AAA</p><p id=plain style="word-spacing:normal">AAA  AAA AAA</p><a id=link href=#destination>ZZZ</a><div id=destination style="height:2000px"></div><script>
 var links=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted spacing link';e.preventDefault();links++;document.title='Spacing link '+links;};
 document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'trusted spacing control';for(var id of ['first','wrapped']){var d=document.getElementById(id),a=d.getAttributeNode('style');d.style.setProperty('word-spacing','12px','important');if(d.style.wordSpacing!=='12px'||d.style.getPropertyPriority('word-spacing')!=='important')throw 'spacing CSSOM';d.style.wordSpacing='10%';if(d.style.wordSpacing!=='12px'||d.getAttributeNode('style')!==a||a.ownerElement!==d)throw 'spacing invalid/Attr';}document.title='Spacing changed';};
 </script></body></html>"#).unwrap();
 let mut app=App::new();let chrome=app.height-app.viewport_height();app.resize(640,360+chrome);app.set_javascript_enabled(true);app.open(&fixture.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
 let id=|a:&App,name:&str|(0..a.document.nodes.len()).find(|&n|a.document.attr(n,"id")==Some(name)).unwrap();let link=id(&app,"link");let neighbor=id(&app,"neighbor");let button=id(&app,"run");let nodes=["first","wrapped","plain"].map(|name|id(&app,name));
 let signature=|a:&App|format!("{:?}|{:?}",a.page.border_rects,a.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
 for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}times.sort_unstable();println!("preserved-spacing App: median_us_per_3_reflows={} batches={times:?}",times[3]);
 let points=|a:&App,n:usize|a.page.runs.iter().filter(|r|a.document.nodes[n].children.contains(&r.node)).flat_map(|r|r.text.chars().enumerate().filter(|(_,c)|*c=='A').map(move|(i,_)|(r.x+r.character_x(i),r.y,r.scale))).collect::<Vec<_>>();
 println!("preserved-spacing observed second_x={:?}",nodes.map(|n|points(&app,n)[3].0));
 let scene=|a:&mut App,changed:bool|{
  let extra=if changed{12}else{8};let canvas=a.draw();let rows=[14,17,17,31,17,17,17];
  for(i,n)in nodes.iter().enumerate(){let glyphs=points(a,*n);assert_eq!(glyphs.len(),9);let gap=12+if i==2{0}else{extra};let wrap=i==1&&(a.width as f32*0.29)<(108+3*gap)as f32;
   for(k,(gx,gy,scale))in glyphs.iter().copied().enumerate(){let word=k/3;let cell=k%3;let origin=match word{0=>80,1=>116+2*gap,_=>if wrap{80}else{152+3*gap}};let dy=if wrap&&word==2{24}else{0};assert_eq!((gx,gy-glyphs[0].1),(origin+cell as i32*12,dy),"preserved spacing App {i}/{k}");assert_eq!(scale,2);
    for y in 0..7{for x in 0..5{let actual=canvas.pixels[(a.content_top()+gy+y*scale-a.scroll)as usize*canvas.width+(gx+x*scale)as usize]&0xffffff;assert_eq!(actual,if rows[y as usize]&(1<<(4-x))!=0{0xa02030}else{0xffffff},"preserved spacing glyph{i}/{k}/{x}/{y}");}}
   }
  }
 };
 scene(&mut app,false);app.resize(560,440+chrome);scene(&mut app,false);app.resize(640,360+chrome);scene(&mut app,false);
 let click=|a:&mut App,n:usize|{let c=a.page.controls.iter().find(|c|c.node==n).unwrap();let(x,y)=(c.x+12,a.content_top()+c.y+12-a.scroll);a.pointer_down(x,y,false);a.pointer_up(x,y);};
 click(&mut app,neighbor);app.paste("spacing editor retained");let editor=|a:&App|{let c=&a.forms.controls[&neighbor];(c.value.text(),c.value.cursor,c.value.anchor,c.value.offset,c.dirty_value,c.owner)};let kept=editor(&app);click(&mut app,button);assert_eq!(app.document.title,"Spacing changed","{}",app.scripting.as_ref().unwrap().report());scene(&mut app,true);assert_eq!(editor(&app),kept);
 for(width,height)in[(560,440),(640,360)]{app.resize(width,height+chrome);app.set_scroll(30);assert_eq!(app.scroll,30);scene(&mut app,true);assert_eq!(editor(&app),kept);let r=app.page.runs.iter().find(|r|app.document.nodes[link].children.contains(&r.node)&&!r.text.is_empty()).unwrap();let(x,y)=(r.x+1,app.content_top()+r.y+1-app.scroll);assert_eq!(app.page.link_node_at(r.x+1,r.y+1),Some(link));let(action,hit)=app.primary_anchor_down(x,y,false);assert!(matches!(action,PlatformAction::None));let hit=hit.unwrap();assert!(app.anchor_hit_valid(&hit,x,y,false,0));app.pointer_cancel();let mouse=crate::scripting::AnchorMouseInput{screen_x:x as f64,screen_y:y as f64,..Default::default()};assert!(matches!(app.activate_anchor(hit,x,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));}
 assert_eq!(app.document.title,"Spacing link 2");assert_eq!(editor(&app),kept);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}
#[test]
fn mixed_spacing_actual_app_pixels_native_styles_input_links_scroll_resize_and_measurement(){
 struct Fixture(PathBuf);impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
 let fixture=Fixture(std::env::temp_dir().join(format!("chezcat-mixed-spacing-{}.html",std::process::id())));
 std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Spacing ready</title><style>
 html,body{margin:0;padding:0;background:white;font-size:16px}
 #run{position:absolute;left:20px;top:20px;width:180px;height:32px}#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
 #first,#wrapped,#plain{position:absolute;left:80px;width:50vw;margin:0;padding:0;line-height:24px;color:#a02030;white-space:pre}
 #first{top:110px}#wrapped{top:170px;width:29vw;white-space:pre-wrap}#plain{top:250px}#link{position:absolute;left:440px;top:110px}
 </style></head><body><button id=run type=button>Change spacing</button><form><input id=neighbor name=neighbor value=seed></form><p id=first style="word-spacing:8px">AAA é AAA AAA</p><p id=wrapped style="word-spacing:8px">AAA  AAA AAA</p><p id=plain style="word-spacing:normal">AAA é AAA AAA</p><a id=link href=#destination>ZZZ</a><div id=destination style="height:2000px"></div><script>
 var links=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted spacing link';e.preventDefault();links++;document.title='Spacing link '+links;};
 document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'trusted spacing control';for(var id of ['first','wrapped']){var d=document.getElementById(id),a=d.getAttributeNode('style');d.style.setProperty('word-spacing','12px','important');if(d.style.wordSpacing!=='12px'||d.style.getPropertyPriority('word-spacing')!=='important')throw 'spacing CSSOM';d.style.wordSpacing='10%';if(d.style.wordSpacing!=='12px'||d.getAttributeNode('style')!==a||a.ownerElement!==d)throw 'spacing invalid/Attr';}document.title='Spacing changed';};
 </script></body></html>"#).unwrap();
 let mut app=App::new();let chrome=app.height-app.viewport_height();app.resize(640,360+chrome);app.set_javascript_enabled(true);app.open(&fixture.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
 let id=|a:&App,name:&str|(0..a.document.nodes.len()).find(|&n|a.document.attr(n,"id")==Some(name)).unwrap();let link=id(&app,"link");let neighbor=id(&app,"neighbor");let button=id(&app,"run");let nodes=["first","wrapped","plain"].map(|name|id(&app,name));
 let signature=|a:&App|format!("{:?}|{:?}",a.page.border_rects,a.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
 for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}times.sort_unstable();println!("mixed-spacing App: median_us_per_3_reflows={} batches={times:?}",times[3]);
 let points=|a:&App,n:usize|a.page.runs.iter().filter(|r|a.document.nodes[n].children.contains(&r.node)).flat_map(|r|r.text.chars().enumerate().filter(|(_,c)|*c=='A').map(move|(i,_)|(r.x+r.character_x(i),r.y,r.scale))).collect::<Vec<_>>();
 println!("mixed-spacing observed second_x={:?}",nodes.map(|n|points(&app,n)[3].0));
 let scene=|a:&mut App,changed:bool|{
  let extra=if changed{12}else{8};let canvas=a.draw();let rows=[14,17,17,31,17,17,17];
  for(i,n)in nodes.iter().enumerate(){let glyphs=points(a,*n);assert_eq!(glyphs.len(),9);let gap=12+if i==2{0}else{extra};let wrap=i==1&&(a.width as f32*0.29)<(108+3*gap)as f32;
   for(k,(gx,gy,scale))in glyphs.iter().copied().enumerate(){let word=k/3;let cell=k%3;let mixed_offset=if i==1{0}else{12};let origin=match word{0=>80,1=>116+mixed_offset+2*gap,_=>if wrap{80}else{152+mixed_offset+3*gap}};let dy=if wrap&&word==2{24}else{0};assert_eq!((gx,gy-glyphs[0].1),(origin+cell as i32*12,dy),"mixed spacing App {i}/{k}");assert_eq!(scale,2);
    for y in 0..7{for x in 0..5{let actual=canvas.pixels[(a.content_top()+gy+y*scale-a.scroll)as usize*canvas.width+(gx+x*scale)as usize]&0xffffff;assert_eq!(actual,if rows[y as usize]&(1<<(4-x))!=0{0xa02030}else{0xffffff},"mixed spacing glyph{i}/{k}/{x}/{y}");}}
   }
   if i!=1 {let(gx,gy,scale)=a.page.runs.iter().filter(|r|a.document.nodes[*n].children.contains(&r.node)).flat_map(|r|r.text.chars().enumerate().filter(|(_,c)|*c=='é').map(move|(j,_)|(r.x+r.character_x(j),r.y,r.scale))).next().unwrap();assert_eq!(gx,116+gap);assert_eq!(scale,2);let mut expected=crate::paint::Canvas::new(12,14);expected.pixels.fill(0xffffff);expected.styled_text(0,0,"é",2,0xa02030,false);for y in 0..14{for x in 0..12{assert_eq!(canvas.pixels[(a.content_top()+gy+y-a.scroll)as usize*canvas.width+(gx+x)as usize]&0xffffff,expected.pixels[y as usize*12+x as usize]&0xffffff,"mixed Unicode glyph{i}/{x}/{y}");}}}
  }
 };
 scene(&mut app,false);app.resize(560,440+chrome);scene(&mut app,false);app.resize(640,360+chrome);scene(&mut app,false);
 let click=|a:&mut App,n:usize|{let c=a.page.controls.iter().find(|c|c.node==n).unwrap();let(x,y)=(c.x+12,a.content_top()+c.y+12-a.scroll);a.pointer_down(x,y,false);a.pointer_up(x,y);};
 click(&mut app,neighbor);app.paste("spacing editor retained");let editor=|a:&App|{let c=&a.forms.controls[&neighbor];(c.value.text(),c.value.cursor,c.value.anchor,c.value.offset,c.dirty_value,c.owner)};let kept=editor(&app);click(&mut app,button);assert_eq!(app.document.title,"Spacing changed","{}",app.scripting.as_ref().unwrap().report());scene(&mut app,true);assert_eq!(editor(&app),kept);
 for(width,height)in[(560,440),(640,360)]{app.resize(width,height+chrome);app.set_scroll(30);assert_eq!(app.scroll,30);scene(&mut app,true);assert_eq!(editor(&app),kept);let r=app.page.runs.iter().find(|r|app.document.nodes[link].children.contains(&r.node)&&!r.text.is_empty()).unwrap();let(x,y)=(r.x+1,app.content_top()+r.y+1-app.scroll);assert_eq!(app.page.link_node_at(r.x+1,r.y+1),Some(link));let(action,hit)=app.primary_anchor_down(x,y,false);assert!(matches!(action,PlatformAction::None));let hit=hit.unwrap();assert!(app.anchor_hit_valid(&hit,x,y,false,0));app.pointer_cancel();let mouse=crate::scripting::AnchorMouseInput{screen_x:x as f64,screen_y:y as f64,..Default::default()};assert!(matches!(app.activate_anchor(hit,x,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));}
 assert_eq!(app.document.title,"Spacing link 2");assert_eq!(editor(&app),kept);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}
#[test]
fn separator_spacing_actual_app_pixels_native_styles_input_links_scroll_resize_and_measurement(){
 struct Fixture(PathBuf);impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
 let fixture=Fixture(std::env::temp_dir().join(format!("chezcat-separator-spacing-{}.html",std::process::id())));
 std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Spacing ready</title><style>
 html,body{margin:0;padding:0;background:white;font-size:16px}
 #run{position:absolute;left:20px;top:20px;width:180px;height:32px}#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
 #first,#wrapped,#plain{position:absolute;left:80px;width:50vw;margin:0;padding:0;line-height:24px;color:#a02030;white-space:pre}
 #first{top:110px;white-space:normal}#wrapped{top:170px;width:29vw;white-space:pre-wrap}#plain{top:250px}#link{position:absolute;left:440px;top:110px}
 </style></head><body><button id=run type=button>Change spacing</button><form><input id=neighbor name=neighbor value=seed></form><p id=first style="word-spacing:8px">AAA AAA AAA</p><p id=wrapped style="word-spacing:8px">AAA  AAA AAA</p><p id=plain style="word-spacing:normal">AAA AAA AAA</p><a id=link href=#destination>ZZZ</a><div id=destination style="height:2000px"></div><script>
 var links=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted spacing link';e.preventDefault();links++;document.title='Spacing link '+links;};
 document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'trusted spacing control';for(var id of ['first','wrapped']){var d=document.getElementById(id),a=d.getAttributeNode('style');d.style.setProperty('word-spacing','12px','important');if(d.style.wordSpacing!=='12px'||d.style.getPropertyPriority('word-spacing')!=='important')throw 'spacing CSSOM';d.style.wordSpacing='10%';if(d.style.wordSpacing!=='12px'||d.getAttributeNode('style')!==a||a.ownerElement!==d)throw 'spacing invalid/Attr';}document.title='Spacing changed';};
 </script></body></html>"#).unwrap();
 let mut app=App::new();let chrome=app.height-app.viewport_height();app.resize(640,360+chrome);app.set_javascript_enabled(true);app.open(&fixture.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
 let id=|a:&App,name:&str|(0..a.document.nodes.len()).find(|&n|a.document.attr(n,"id")==Some(name)).unwrap();let link=id(&app,"link");let neighbor=id(&app,"neighbor");let button=id(&app,"run");let nodes=["first","wrapped","plain"].map(|name|id(&app,name));
 let signature=|a:&App|format!("{:?}|{:?}",a.page.border_rects,a.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
 for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}times.sort_unstable();println!("separator-spacing App: median_us_per_3_reflows={} batches={times:?}",times[3]);
 let points=|a:&App,n:usize|a.page.runs.iter().filter(|r|a.document.nodes[n].children.contains(&r.node)).flat_map(|r|r.text.chars().enumerate().filter(|(_,c)|*c=='A').map(move|(i,_)|(r.x+r.character_x(i),r.y,r.scale))).collect::<Vec<_>>();
 println!("separator-spacing observed second_x={:?}",nodes.map(|n|points(&app,n)[3].0));
 let scene=|a:&mut App,changed:bool|{
  let extra=if changed{12}else{8};let canvas=a.draw();let rows=[14,17,17,31,17,17,17];
  for(i,n)in nodes.iter().enumerate(){let glyphs=points(a,*n);assert_eq!(glyphs.len(),9);let gap=12+if i==2{0}else{extra};let wrap=i==1&&(a.width as f32*0.29)<(108+3*gap)as f32;
   for(k,(gx,gy,scale))in glyphs.iter().copied().enumerate(){let word=k/3;let cell=k%3;let origin=if i==1{match word{0=>80,1=>116+2*gap,_=>if wrap{80}else{152+3*gap}}}else{80+word as i32*(36+gap)};let dy=if wrap&&word==2{24}else{0};assert_eq!((gx,gy-glyphs[0].1),(origin+cell as i32*12,dy),"separator spacing App {i}/{k}");assert_eq!(scale,2);
    for y in 0..7{for x in 0..5{let actual=canvas.pixels[(a.content_top()+gy+y*scale-a.scroll)as usize*canvas.width+(gx+x*scale)as usize]&0xffffff;assert_eq!(actual,if rows[y as usize]&(1<<(4-x))!=0{0xa02030}else{0xffffff},"separator spacing glyph{i}/{k}/{x}/{y}");}}
   }
   if i!=1 {for(gx,gy,scale)in a.page.runs.iter().filter(|r|a.document.nodes[*n].children.contains(&r.node)).flat_map(|r|r.text.chars().enumerate().filter(|(_,c)|*c==' ').map(move|(j,_)|(r.x+r.character_x(j),r.y,r.scale))){assert_eq!(scale,2);let mut expected=crate::paint::Canvas::new(12,14);expected.pixels.fill(0xffffff);expected.styled_text(0,0," ",2,0xa02030,false);for y in 0..14{for x in 0..12{assert_eq!(canvas.pixels[(a.content_top()+gy+y-a.scroll)as usize*canvas.width+(gx+x)as usize]&0xffffff,expected.pixels[y as usize*12+x as usize]&0xffffff,"separator glyph{i}/{x}/{y}");}}}}
  }
 };
 scene(&mut app,false);app.resize(560,440+chrome);scene(&mut app,false);app.resize(640,360+chrome);scene(&mut app,false);
 let click=|a:&mut App,n:usize|{let c=a.page.controls.iter().find(|c|c.node==n).unwrap();let(x,y)=(c.x+12,a.content_top()+c.y+12-a.scroll);a.pointer_down(x,y,false);a.pointer_up(x,y);};
 click(&mut app,neighbor);app.paste("spacing editor retained");let editor=|a:&App|{let c=&a.forms.controls[&neighbor];(c.value.text(),c.value.cursor,c.value.anchor,c.value.offset,c.dirty_value,c.owner)};let kept=editor(&app);click(&mut app,button);assert_eq!(app.document.title,"Spacing changed","{}",app.scripting.as_ref().unwrap().report());scene(&mut app,true);assert_eq!(editor(&app),kept);
 for(width,height)in[(560,440),(640,360)]{app.resize(width,height+chrome);app.set_scroll(30);assert_eq!(app.scroll,30);scene(&mut app,true);assert_eq!(editor(&app),kept);let r=app.page.runs.iter().find(|r|app.document.nodes[link].children.contains(&r.node)&&!r.text.is_empty()).unwrap();let(x,y)=(r.x+1,app.content_top()+r.y+1-app.scroll);assert_eq!(app.page.link_node_at(r.x+1,r.y+1),Some(link));let(action,hit)=app.primary_anchor_down(x,y,false);assert!(matches!(action,PlatformAction::None));let hit=hit.unwrap();assert!(app.anchor_hit_valid(&hit,x,y,false,0));app.pointer_cancel();let mouse=crate::scripting::AnchorMouseInput{screen_x:x as f64,screen_y:y as f64,..Default::default()};assert!(matches!(app.activate_anchor(hit,x,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));}
 assert_eq!(app.document.title,"Spacing link 2");assert_eq!(editor(&app),kept);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}
#[test]
fn letter_spacing_actual_app_pixels_native_styles_input_links_scroll_resize_and_measurement(){
 struct Fixture(PathBuf);impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
 let fixture=Fixture(std::env::temp_dir().join(format!("chezcat-letter-spacing-{}.html",std::process::id())));
 std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Spacing ready</title><style>
 html,body{margin:0;padding:0;background:white;font-size:16px}
 #run{position:absolute;left:20px;top:20px;width:180px;height:32px}#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
 #first,#wrapped,#plain{position:absolute;left:80px;width:50vw;margin:0;padding:0;line-height:24px;color:#a02030;white-space:pre}
 #first{top:110px;white-space:normal}#wrapped{top:170px;width:29vw;white-space:normal}#plain{top:250px}#link{position:absolute;left:440px;top:110px}
 </style></head><body><button id=run type=button>Change spacing</button><form><input id=neighbor name=neighbor value=seed></form><p id=first style="letter-spacing:8px">AAA AAA AAA</p><p id=wrapped style="letter-spacing:8px">AAA AAA AAA</p><p id=plain style="letter-spacing:normal">AAA AAA AAA</p><a id=link href=#destination>ZZZ</a><div id=destination style="height:2000px"></div><script>
 var links=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted spacing link';e.preventDefault();links++;document.title='Spacing link '+links;};
 document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'trusted spacing control';for(var id of ['first','wrapped']){var d=document.getElementById(id),a=d.getAttributeNode('style');d.style.setProperty('letter-spacing','12px','important');if(d.style.letterSpacing!=='12px'||d.style.getPropertyPriority('letter-spacing')!=='important')throw 'spacing CSSOM';d.style.letterSpacing='10%';if(d.style.letterSpacing!=='12px'||d.getAttributeNode('style')!==a||a.ownerElement!==d)throw 'spacing invalid/Attr';}document.title='Spacing changed';};
 </script></body></html>"#).unwrap();
 let mut app=App::new();let chrome=app.height-app.viewport_height();app.resize(640,360+chrome);app.set_javascript_enabled(true);app.open(&fixture.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
 let id=|a:&App,name:&str|(0..a.document.nodes.len()).find(|&n|a.document.attr(n,"id")==Some(name)).unwrap();let link=id(&app,"link");let neighbor=id(&app,"neighbor");let button=id(&app,"run");let nodes=["first","wrapped","plain"].map(|name|id(&app,name));
 let signature=|a:&App|format!("{:?}|{:?}",a.page.border_rects,a.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
 for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}times.sort_unstable();println!("letter-spacing App: median_us_per_3_reflows={} batches={times:?}",times[3]);
 let points=|a:&App,n:usize|a.page.runs.iter().filter(|r|a.document.nodes[n].children.contains(&r.node)).flat_map(|r|r.text.chars().enumerate().filter(|(_,c)|*c=='A').map(move|(i,_)|(r.x+r.character_x(i),r.y,r.scale))).collect::<Vec<_>>();
 println!("letter-spacing observed second_x={:?}",nodes.map(|n|points(&app,n)[3].0));
 let scene=|a:&mut App,changed:bool|{
  let extra=if changed{12}else{8};let canvas=a.draw();let rows=[14,17,17,31,17,17,17];
  for(i,n)in nodes.iter().enumerate(){let glyphs=points(a,*n);assert_eq!(glyphs.len(),9);let gap=12+if i==2{0}else{extra};let wrap=i==1&&(a.width as f32*0.29)<(132+10*extra)as f32;
   for(k,(gx,gy,scale))in glyphs.iter().copied().enumerate(){let word=k/3;let cell=k%3;let origin=if wrap&&word==2{80}else{80+word as i32*4*gap};let dy=if wrap&&word==2{24}else{0};assert_eq!((gx,gy-glyphs[0].1),(origin+cell as i32*gap,dy),"letter spacing App {i}/{k}");assert_eq!(scale,2);
    for y in 0..7{for x in 0..5{let actual=canvas.pixels[(a.content_top()+gy+y*scale-a.scroll)as usize*canvas.width+(gx+x*scale)as usize]&0xffffff;assert_eq!(actual,if rows[y as usize]&(1<<(4-x))!=0{0xa02030}else{0xffffff},"letter spacing glyph{i}/{k}/{x}/{y}");}}
   }

  }
 };
 scene(&mut app,false);app.resize(560,440+chrome);scene(&mut app,false);app.resize(640,360+chrome);scene(&mut app,false);
 let click=|a:&mut App,n:usize|{let c=a.page.controls.iter().find(|c|c.node==n).unwrap();let(x,y)=(c.x+12,a.content_top()+c.y+12-a.scroll);a.pointer_down(x,y,false);a.pointer_up(x,y);};
 click(&mut app,neighbor);app.paste("spacing editor retained");let editor=|a:&App|{let c=&a.forms.controls[&neighbor];(c.value.text(),c.value.cursor,c.value.anchor,c.value.offset,c.dirty_value,c.owner)};let kept=editor(&app);click(&mut app,button);assert_eq!(app.document.title,"Spacing changed","{}",app.scripting.as_ref().unwrap().report());scene(&mut app,true);assert_eq!(editor(&app),kept);
 for(width,height)in[(560,440),(640,360)]{app.resize(width,height+chrome);app.set_scroll(30);assert_eq!(app.scroll,30);scene(&mut app,true);assert_eq!(editor(&app),kept);let r=app.page.runs.iter().find(|r|app.document.nodes[link].children.contains(&r.node)&&!r.text.is_empty()).unwrap();let(x,y)=(r.x+1,app.content_top()+r.y+1-app.scroll);assert_eq!(app.page.link_node_at(r.x+1,r.y+1),Some(link));let(action,hit)=app.primary_anchor_down(x,y,false);assert!(matches!(action,PlatformAction::None));let hit=hit.unwrap();assert!(app.anchor_hit_valid(&hit,x,y,false,0));app.pointer_cancel();let mouse=crate::scripting::AnchorMouseInput{screen_x:x as f64,screen_y:y as f64,..Default::default()};assert!(matches!(app.activate_anchor(hit,x,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));}
 assert_eq!(app.document.title,"Spacing link 2");assert_eq!(editor(&app),kept);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}
#[test]
fn computed_spacing_actual_app_pixels_native_styles_input_links_scroll_resize_and_measurement(){
 struct Fixture(PathBuf);impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
 let fixture=Fixture(std::env::temp_dir().join(format!("chezcat-computed-spacing-{}.html",std::process::id())));
 std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Spacing ready</title><style>
 html,body{margin:0;padding:0;background:white;font-size:16px}
 #run{position:absolute;left:20px;top:20px;width:180px;height:32px}#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
 #first,#wrapped,#plain{position:absolute;left:80px;width:50vw;margin:0;padding:0;line-height:24px;color:#a02030;white-space:pre}
 #first{top:110px;white-space:normal}#wrapped{top:170px;width:29vw;white-space:normal}#plain{top:250px}#link{position:absolute;left:440px;top:110px}
 </style></head><body><button id=run type=button>Change spacing</button><form><input id=neighbor name=neighbor value=seed></form><p id=first style="letter-spacing:8px">AAA AAA AAA</p><p id=wrapped style="letter-spacing:8px">AAA AAA AAA</p><p id=plain style="letter-spacing:normal">AAA AAA AAA</p><a id=link href=#destination>ZZZ</a><div id=destination style="height:2000px"></div><script>
 var links=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted spacing link';e.preventDefault();links++;document.title='Spacing link '+links;};
 document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'trusted spacing control';for(var id of ['first','wrapped']){var d=document.getElementById(id),a=d.getAttributeNode('style'),s=getComputedStyle(d);if(!('letterSpacing' in s)||!('wordSpacing' in s)){document.title='Computed spacing missing';return;}if(s.letterSpacing!=='8px'||s.wordSpacing!=='0px'||s.getPropertyValue('LETTER-SPACING')!=='8px')throw 'computed spacing before';d.style.setProperty('letter-spacing',(parseFloat(s.letterSpacing)+4)+'px','important');if(d.style.letterSpacing!=='12px'||s.letterSpacing!=='12px'||d.style.getPropertyPriority('letter-spacing')!=='important')throw 'live computed spacing';d.style.letterSpacing='10%';if(s.letterSpacing!=='12px'||d.getAttributeNode('style')!==a||a.ownerElement!==d)throw 'spacing invalid/Attr';}document.title='Spacing changed';};
 </script></body></html>"#).unwrap();
 let mut app=App::new();let chrome=app.height-app.viewport_height();app.resize(640,360+chrome);app.set_javascript_enabled(true);app.open(&fixture.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
 let id=|a:&App,name:&str|(0..a.document.nodes.len()).find(|&n|a.document.attr(n,"id")==Some(name)).unwrap();let link=id(&app,"link");let neighbor=id(&app,"neighbor");let button=id(&app,"run");let nodes=["first","wrapped","plain"].map(|name|id(&app,name));
 let signature=|a:&App|format!("{:?}|{:?}",a.page.border_rects,a.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
 for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}times.sort_unstable();println!("computed-spacing App: median_us_per_3_reflows={} batches={times:?}",times[3]);
 let points=|a:&App,n:usize|a.page.runs.iter().filter(|r|a.document.nodes[n].children.contains(&r.node)).flat_map(|r|r.text.chars().enumerate().filter(|(_,c)|*c=='A').map(move|(i,_)|(r.x+r.character_x(i),r.y,r.scale))).collect::<Vec<_>>();
 println!("letter-spacing observed second_x={:?}",nodes.map(|n|points(&app,n)[3].0));
 let scene=|a:&mut App,changed:bool|{
  let extra=if changed{12}else{8};let canvas=a.draw();let rows=[14,17,17,31,17,17,17];
  for(i,n)in nodes.iter().enumerate(){let glyphs=points(a,*n);assert_eq!(glyphs.len(),9);let gap=12+if i==2{0}else{extra};let wrap=i==1&&(a.width as f32*0.29)<(132+10*extra)as f32;
   for(k,(gx,gy,scale))in glyphs.iter().copied().enumerate(){let word=k/3;let cell=k%3;let origin=if wrap&&word==2{80}else{80+word as i32*4*gap};let dy=if wrap&&word==2{24}else{0};assert_eq!((gx,gy-glyphs[0].1),(origin+cell as i32*gap,dy),"letter spacing App {i}/{k}");assert_eq!(scale,2);
    for y in 0..7{for x in 0..5{let actual=canvas.pixels[(a.content_top()+gy+y*scale-a.scroll)as usize*canvas.width+(gx+x*scale)as usize]&0xffffff;assert_eq!(actual,if rows[y as usize]&(1<<(4-x))!=0{0xa02030}else{0xffffff},"letter spacing glyph{i}/{k}/{x}/{y}");}}
   }

  }
 };
 scene(&mut app,false);app.resize(560,440+chrome);scene(&mut app,false);app.resize(640,360+chrome);scene(&mut app,false);
 let click=|a:&mut App,n:usize|{let c=a.page.controls.iter().find(|c|c.node==n).unwrap();let(x,y)=(c.x+12,a.content_top()+c.y+12-a.scroll);a.pointer_down(x,y,false);a.pointer_up(x,y);};
 click(&mut app,neighbor);app.paste("spacing editor retained");let editor=|a:&App|{let c=&a.forms.controls[&neighbor];(c.value.text(),c.value.cursor,c.value.anchor,c.value.offset,c.dirty_value,c.owner)};let kept=editor(&app);click(&mut app,button);assert_eq!(app.document.title,"Spacing changed","{}",app.scripting.as_ref().unwrap().report());scene(&mut app,true);assert_eq!(editor(&app),kept);
 for(width,height)in[(560,440),(640,360)]{app.resize(width,height+chrome);app.set_scroll(30);assert_eq!(app.scroll,30);scene(&mut app,true);assert_eq!(editor(&app),kept);let r=app.page.runs.iter().find(|r|app.document.nodes[link].children.contains(&r.node)&&!r.text.is_empty()).unwrap();let(x,y)=(r.x+1,app.content_top()+r.y+1-app.scroll);assert_eq!(app.page.link_node_at(r.x+1,r.y+1),Some(link));let(action,hit)=app.primary_anchor_down(x,y,false);assert!(matches!(action,PlatformAction::None));let hit=hit.unwrap();assert!(app.anchor_hit_valid(&hit,x,y,false,0));app.pointer_cancel();let mouse=crate::scripting::AnchorMouseInput{screen_x:x as f64,screen_y:y as f64,..Default::default()};assert!(matches!(app.activate_anchor(hit,x,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));}
 assert_eq!(app.document.title,"Spacing link 2");assert_eq!(editor(&app),kept);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}

#[test]
fn overflow_wrap_actual_app_clipping_pixels_input_links_scroll_resize_and_measurement(){
 struct Fixture(PathBuf);impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
 let fixture=Fixture(std::env::temp_dir().join(format!("chezcat-overflow-wrap-{}.html",std::process::id())));
 std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Wrapping ready</title><style>
 html,body{margin:0;padding:0;background:white;font-size:16px}
 #run{position:absolute;left:20px;top:20px;width:180px;height:32px}#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
 #label{position:absolute;left:80px;top:110px;width:25vw;line-height:24px;color:#a02030;overflow:hidden;overflow-wrap:anywhere}
 #link{position:absolute;left:440px;top:110px}
 </style></head><body><button id=run type=button>Wrap identifier</button><form><input id=neighbor name=neighbor value=seed></form><div id=label>AAAAAAAAAAAAAAAAAAAAAAAA</div><a id=link href=#destination>ZZZ</a><div id=destination style="height:2000px"></div><script>
 var links=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted wrapping link';e.preventDefault();links++;document.title='Wrapping link '+links;};
 document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'trusted wrapping control';var d=document.getElementById('label'),s=d.style,c=getComputedStyle(d);if(!('overflowWrap' in s)||!('wordWrap' in c)){document.title='Wrapping missing';return;}s.wordWrap='break-word';if(s.overflowWrap!=='break-word'||c.overflowWrap!=='break-word'||c.getPropertyValue('word-wrap')!=='break-word')throw 'native alias wrapping';document.title='Wrapping changed';};
 </script></body></html>"#).unwrap();
 let mut app=App::new();let chrome=app.height-app.viewport_height();app.resize(640,360+chrome);app.set_javascript_enabled(true);app.open(&fixture.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
 let id=|a:&App,name:&str|(0..a.document.nodes.len()).find(|&n|a.document.attr(n,"id")==Some(name)).unwrap();let label=id(&app,"label");let link=id(&app,"link");let neighbor=id(&app,"neighbor");let button=id(&app,"run");
 let signature=|a:&App|format!("{:?}|{:?}",a.page.border_rects,a.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
 for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}times.sort_unstable();println!("overflow-wrap App: median_us_per_3_reflows={} batches={times:?}",times[3]);
 let points=|a:&App|a.page.runs.iter().filter(|r|a.document.nodes[label].children.contains(&r.node)).flat_map(|r|r.text.chars().enumerate().map(move|(i,c)|(c,r.x+r.character_x(i),r.y,r.scale))).collect::<Vec<_>>();
 let before=points(&app);assert_eq!(before.len(),24);println!("overflow-wrap App: initial_first={:?} initial_last={:?}",before[0],before[23]);
 let before_pixels=app.draw().pixels.iter().filter(|&&c|c&0xffffff==0xa02030).count();println!("overflow-wrap App: before_visible_label_pixels={before_pixels}");
 let click=|a:&mut App,n:usize|{let c=a.page.controls.iter().find(|c|c.node==n).unwrap();let(x,y)=(c.x+12,a.content_top()+c.y+12-a.scroll);a.pointer_down(x,y,false);a.pointer_up(x,y);};
 click(&mut app,neighbor);app.paste("wrapping editor retained");let editor=|a:&App|{let c=&a.forms.controls[&neighbor];(c.value.text(),c.value.cursor,c.value.anchor,c.value.offset,c.dirty_value,c.owner)};let kept=editor(&app);click(&mut app,button);assert_eq!(app.document.title,"Wrapping changed","{}",app.scripting.as_ref().unwrap().report());
 let scene=|a:&mut App|{let glyphs=points(a);assert_eq!(glyphs.len(),24);let width=a.page.border_rects[label].unwrap().width;let columns=width/12;let canvas=a.draw();let rows=[14,17,17,31,17,17,17];
 for(k,(c,gx,gy,scale))in glyphs.iter().copied().enumerate(){assert_eq!(c,'A');assert_eq!((gx,gy-glyphs[0].2),(80+(k as i32%columns)*12,(k as i32/columns)*24));assert_eq!(scale,2);assert!(gx+12<=80+width);
 for y in 0..7{for x in 0..5{let pixel=canvas.pixels[(a.content_top()+gy+y*scale-a.scroll)as usize*canvas.width+(gx+x*scale)as usize]&0xffffff;assert_eq!(pixel,if rows[y as usize]&(1<<(4-x))!=0{0xa02030}else{0xffffff},"wrapped glyph{k}/{x}/{y}");}}
 }
 };
 scene(&mut app);let after_pixels=app.draw().pixels.iter().filter(|&&c|c&0xffffff==0xa02030).count();assert_eq!(after_pixels,24*72);println!("overflow-wrap App: after_visible_label_pixels={after_pixels} glyphs=24");
 for(width,height)in[(560,440),(640,360)]{app.resize(width,height+chrome);app.set_scroll(30);assert_eq!(app.scroll,30);scene(&mut app);assert_eq!(editor(&app),kept);let r=app.page.runs.iter().find(|r|app.document.nodes[link].children.contains(&r.node)&&!r.text.is_empty()).unwrap();let(x,y)=(r.x+1,app.content_top()+r.y+1-app.scroll);assert_eq!(app.page.link_node_at(r.x+1,r.y+1),Some(link));let(action,hit)=app.primary_anchor_down(x,y,false);assert!(matches!(action,PlatformAction::None));let hit=hit.unwrap();assert!(app.anchor_hit_valid(&hit,x,y,false,0));app.pointer_cancel();let mouse=crate::scripting::AnchorMouseInput{screen_x:x as f64,screen_y:y as f64,..Default::default()};assert!(matches!(app.activate_anchor(hit,x,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));}
 assert_eq!(app.document.title,"Wrapping link 2");assert_eq!(editor(&app),kept);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}


#[test]
fn inline_boundary_actual_app_word_priority_pixels_input_links_scroll_resize_and_measurement(){
 struct Fixture(PathBuf);impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
 let fixture=Fixture(std::env::temp_dir().join(format!("chezcat-inline-boundary-{}.html",std::process::id())));
 std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Wrapping ready</title><style>
 html,body{margin:0;padding:0;background:white;font-size:16px}
 #run{position:absolute;left:20px;top:20px;width:180px;height:32px}#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
 #label{position:absolute;left:80px;top:110px;width:25vw;line-height:24px;color:#a02030;overflow:hidden;overflow-wrap:anywhere}
 #link{position:absolute;left:440px;top:110px}
 </style></head><body><button id=run type=button>Wrap identifier</button><form><input id=neighbor name=neighbor value=seed></form><div id=label>AA AAAAAA<span>AAAAAA</span></div><a id=link href=#destination>ZZZ</a><div id=destination style="height:2000px"></div><script>
 var links=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted wrapping link';e.preventDefault();links++;document.title='Wrapping link '+links;};
 document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'trusted wrapping control';var d=document.getElementById('label'),s=d.style,c=getComputedStyle(d);if(!('overflowWrap' in s)||!('wordWrap' in c)){document.title='Wrapping missing';return;}s.wordWrap='break-word';if(s.overflowWrap!=='break-word'||c.overflowWrap!=='break-word'||c.getPropertyValue('word-wrap')!=='break-word')throw 'native alias wrapping';document.title='Wrapping changed';};
 </script></body></html>"#).unwrap();
 let mut app=App::new();let chrome=app.height-app.viewport_height();app.resize(640,360+chrome);app.set_javascript_enabled(true);app.open(&fixture.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
 let id=|a:&App,name:&str|(0..a.document.nodes.len()).find(|&n|a.document.attr(n,"id")==Some(name)).unwrap();let label=id(&app,"label");let link=id(&app,"link");let neighbor=id(&app,"neighbor");let button=id(&app,"run");
 let signature=|a:&App|format!("{:?}|{:?}",a.page.border_rects,a.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
 for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}times.sort_unstable();println!("inline-boundary App: median_us_per_3_reflows={} batches={times:?}",times[3]);
 let points=|a:&App|a.page.runs.iter().filter(|r|a.document.nodes[label].children.iter().any(|&n|n==r.node||a.document.nodes[n].children.contains(&r.node))).flat_map(|r|r.text.chars().enumerate().filter(|(_,c)|c.is_ascii_alphanumeric()).map(move|(i,c)|(c,r.x+r.character_x(i),r.y,r.scale))).collect::<Vec<_>>();
 let before=points(&app);assert_eq!(before.len(),14);println!("inline-boundary App: initial_first={:?} initial_last={:?}",before[0],before[13]);
 let before_pixels=app.draw().pixels.iter().filter(|&&c|c&0xffffff==0xa02030).count();println!("inline-boundary App: before_visible_label_pixels={before_pixels}");
 let click=|a:&mut App,n:usize|{let c=a.page.controls.iter().find(|c|c.node==n).unwrap();let(x,y)=(c.x+12,a.content_top()+c.y+12-a.scroll);a.pointer_down(x,y,false);a.pointer_up(x,y);};
 click(&mut app,neighbor);app.paste("wrapping editor retained");let editor=|a:&App|{let c=&a.forms.controls[&neighbor];(c.value.text(),c.value.cursor,c.value.anchor,c.value.offset,c.dirty_value,c.owner)};let kept=editor(&app);click(&mut app,button);assert_eq!(app.document.title,"Wrapping changed","{}",app.scripting.as_ref().unwrap().report());
 let scene=|a:&mut App|{let glyphs=points(a);assert_eq!(glyphs.len(),14);let width=a.page.border_rects[label].unwrap().width;let columns=width/12;let canvas=a.draw();let rows=[14,17,17,31,17,17,17];
 for(k,(c,gx,gy,scale))in glyphs.iter().copied().enumerate(){assert_eq!(c,'A');assert!(columns>=12);let(expected_x,expected_y)=if k<2{(80+k as i32*12,0)}else{(80+(k as i32-2)*12,24)};assert_eq!((gx,gy-glyphs[0].2),(expected_x,expected_y),"ordinary boundary before fragmented word");assert_eq!(scale,2);assert!(gx+12<=80+width);
 for y in 0..7{for x in 0..5{let pixel=canvas.pixels[(a.content_top()+gy+y*scale-a.scroll)as usize*canvas.width+(gx+x*scale)as usize]&0xffffff;assert_eq!(pixel,if rows[y as usize]&(1<<(4-x))!=0{0xa02030}else{0xffffff},"wrapped glyph{k}/{x}/{y}");}}
 }
 };
 scene(&mut app);let after_pixels=app.draw().pixels.iter().filter(|&&c|c&0xffffff==0xa02030).count();assert_eq!(after_pixels,14*72);println!("inline-boundary App: after_visible_label_pixels={after_pixels} glyphs=14");
 for(width,height)in[(600,440),(640,360)]{app.resize(width,height+chrome);app.set_scroll(30);assert_eq!(app.scroll,30);scene(&mut app);assert_eq!(editor(&app),kept);let r=app.page.runs.iter().find(|r|app.document.nodes[link].children.contains(&r.node)&&!r.text.is_empty()).unwrap();let(x,y)=(r.x+1,app.content_top()+r.y+1-app.scroll);assert_eq!(app.page.link_node_at(r.x+1,r.y+1),Some(link));let(action,hit)=app.primary_anchor_down(x,y,false);assert!(matches!(action,PlatformAction::None));let hit=hit.unwrap();assert!(app.anchor_hit_valid(&hit,x,y,false,0));app.pointer_cancel();let mouse=crate::scripting::AnchorMouseInput{screen_x:x as f64,screen_y:y as f64,..Default::default()};assert!(matches!(app.activate_anchor(hit,x,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));}
 assert_eq!(app.document.title,"Wrapping link 2");assert_eq!(editor(&app),kept);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}

#[test]
fn normal_boundary_actual_app_word_priority_pixels_input_links_scroll_resize_and_measurement(){
 struct Fixture(PathBuf);impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
 let fixture=Fixture(std::env::temp_dir().join(format!("chezcat-normal-boundary-{}.html",std::process::id())));
 std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Wrapping ready</title><style>
 html,body{margin:0;padding:0;background:white;font-size:16px}
 #run{position:absolute;left:20px;top:20px;width:180px;height:32px}#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
 #label{position:absolute;left:80px;top:110px;width:25vw;line-height:24px;color:#a02030;overflow:hidden;overflow-wrap:normal}
 #link{position:absolute;left:440px;top:110px}
 </style></head><body><button id=run type=button>Wrap identifier</button><form><input id=neighbor name=neighbor value=seed></form><div id=label>AA AAAAAA<span>AAAAAA</span></div><a id=link href=#destination>ZZZ</a><div id=destination style="height:2000px"></div><script>
 var links=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted wrapping link';e.preventDefault();links++;document.title='Wrapping link '+links;};
 document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'trusted wrapping control';var d=document.getElementById('label'),s=d.style,c=getComputedStyle(d);if(!('overflowWrap' in s)||!('wordWrap' in c)){document.title='Wrapping missing';return;}s.wordWrap='normal';if(s.overflowWrap!=='normal'||c.overflowWrap!=='normal'||c.getPropertyValue('word-wrap')!=='normal')throw 'native alias wrapping';document.title='Wrapping changed';};
 </script></body></html>"#).unwrap();
 let mut app=App::new();let chrome=app.height-app.viewport_height();app.resize(640,360+chrome);app.set_javascript_enabled(true);app.open(&fixture.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
 let id=|a:&App,name:&str|(0..a.document.nodes.len()).find(|&n|a.document.attr(n,"id")==Some(name)).unwrap();let label=id(&app,"label");let link=id(&app,"link");let neighbor=id(&app,"neighbor");let button=id(&app,"run");
 let signature=|a:&App|format!("{:?}|{:?}",a.page.border_rects,a.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
 for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}times.sort_unstable();println!("normal-boundary App: median_us_per_3_reflows={} batches={times:?}",times[3]);
 let points=|a:&App|a.page.runs.iter().filter(|r|a.document.nodes[label].children.iter().any(|&n|n==r.node||a.document.nodes[n].children.contains(&r.node))).flat_map(|r|r.text.chars().enumerate().filter(|(_,c)|c.is_ascii_alphanumeric()).map(move|(i,c)|(c,r.x+r.character_x(i),r.y,r.scale))).collect::<Vec<_>>();
 let before=points(&app);assert_eq!(before.len(),14);println!("normal-boundary App: initial_first={:?} initial_last={:?}",before[0],before[13]);
 let before_pixels=app.draw().pixels.iter().filter(|&&c|c&0xffffff==0xa02030).count();println!("normal-boundary App: before_visible_label_pixels={before_pixels}");
 let click=|a:&mut App,n:usize|{let c=a.page.controls.iter().find(|c|c.node==n).unwrap();let(x,y)=(c.x+12,a.content_top()+c.y+12-a.scroll);a.pointer_down(x,y,false);a.pointer_up(x,y);};
 click(&mut app,neighbor);app.paste("wrapping editor retained");let editor=|a:&App|{let c=&a.forms.controls[&neighbor];(c.value.text(),c.value.cursor,c.value.anchor,c.value.offset,c.dirty_value,c.owner)};let kept=editor(&app);click(&mut app,button);assert_eq!(app.document.title,"Wrapping changed","{}",app.scripting.as_ref().unwrap().report());
 let scene=|a:&mut App|{let glyphs=points(a);assert_eq!(glyphs.len(),14);let width=a.page.border_rects[label].unwrap().width;let columns=width/12;let canvas=a.draw();let rows=[14,17,17,31,17,17,17];
 for(k,(c,gx,gy,scale))in glyphs.iter().copied().enumerate(){assert_eq!(c,'A');assert!(columns>=12);let(expected_x,expected_y)=if k<2{(80+k as i32*12,0)}else{(80+(k as i32-2)*12,24)};assert_eq!((gx,gy-glyphs[0].2),(expected_x,expected_y),"ordinary boundary before fragmented word");assert_eq!(scale,2);assert!(gx+12<=80+width);
 for y in 0..7{for x in 0..5{let pixel=canvas.pixels[(a.content_top()+gy+y*scale-a.scroll)as usize*canvas.width+(gx+x*scale)as usize]&0xffffff;assert_eq!(pixel,if rows[y as usize]&(1<<(4-x))!=0{0xa02030}else{0xffffff},"wrapped glyph{k}/{x}/{y}");}}
 }
 };
 scene(&mut app);let after_pixels=app.draw().pixels.iter().filter(|&&c|c&0xffffff==0xa02030).count();assert_eq!(after_pixels,14*72);println!("normal-boundary App: after_visible_label_pixels={after_pixels} glyphs=14");
 for(width,height)in[(600,440),(640,360)]{app.resize(width,height+chrome);app.set_scroll(30);assert_eq!(app.scroll,30);scene(&mut app);assert_eq!(editor(&app),kept);let r=app.page.runs.iter().find(|r|app.document.nodes[link].children.contains(&r.node)&&!r.text.is_empty()).unwrap();let(x,y)=(r.x+1,app.content_top()+r.y+1-app.scroll);assert_eq!(app.page.link_node_at(r.x+1,r.y+1),Some(link));let(action,hit)=app.primary_anchor_down(x,y,false);assert!(matches!(action,PlatformAction::None));let hit=hit.unwrap();assert!(app.anchor_hit_valid(&hit,x,y,false,0));app.pointer_cancel();let mouse=crate::scripting::AnchorMouseInput{screen_x:x as f64,screen_y:y as f64,..Default::default()};assert!(matches!(app.activate_anchor(hit,x,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));}
 assert_eq!(app.document.title,"Wrapping link 2");assert_eq!(editor(&app),kept);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}

#[test]
fn preserved_boundary_actual_app_word_priority_pixels_input_links_scroll_resize_and_measurement(){
 struct Fixture(PathBuf);impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
 let fixture=Fixture(std::env::temp_dir().join(format!("chezcat-preserved-boundary-{}.html",std::process::id())));
 std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Wrapping ready</title><style>
 html,body{margin:0;padding:0;background:white;font-size:16px}
 #run{position:absolute;left:20px;top:20px;width:180px;height:32px}#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
 #label{position:absolute;left:80px;top:110px;width:25vw;line-height:24px;color:#a02030;overflow:hidden;overflow-wrap:normal;white-space:pre-wrap}
 #link{position:absolute;left:440px;top:110px}
 </style></head><body><button id=run type=button>Wrap identifier</button><form><input id=neighbor name=neighbor value=seed></form><div id=label>AA AAAAAA<span>AAAAAA</span></div><a id=link href=#destination>ZZZ</a><div id=destination style="height:2000px"></div><script>
 var links=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted wrapping link';e.preventDefault();links++;document.title='Wrapping link '+links;};
 document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'trusted wrapping control';var d=document.getElementById('label'),s=d.style,c=getComputedStyle(d);if(!('whiteSpace' in s)||!('whiteSpace' in c)){document.title='Wrapping missing';return;}s.whiteSpace='break-spaces';if(s.whiteSpace!=='break-spaces'||c.whiteSpace!=='break-spaces'||c.getPropertyValue('white-space')!=='break-spaces')throw 'native alias wrapping';document.title='Wrapping changed';};
 </script></body></html>"#).unwrap();
 let mut app=App::new();let chrome=app.height-app.viewport_height();app.resize(640,360+chrome);app.set_javascript_enabled(true);app.open(&fixture.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
 let id=|a:&App,name:&str|(0..a.document.nodes.len()).find(|&n|a.document.attr(n,"id")==Some(name)).unwrap();let label=id(&app,"label");let link=id(&app,"link");let neighbor=id(&app,"neighbor");let button=id(&app,"run");
 let signature=|a:&App|format!("{:?}|{:?}",a.page.border_rects,a.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
 for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}times.sort_unstable();println!("preserved-boundary App: median_us_per_3_reflows={} batches={times:?}",times[3]);
 let points=|a:&App|a.page.runs.iter().filter(|r|a.document.nodes[label].children.iter().any(|&n|n==r.node||a.document.nodes[n].children.contains(&r.node))).flat_map(|r|r.text.chars().enumerate().filter(|(_,c)|c.is_ascii_alphanumeric()).map(move|(i,c)|(c,r.x+r.character_x(i),r.y,r.scale))).collect::<Vec<_>>();
 let before=points(&app);assert_eq!(before.len(),14);println!("preserved-boundary App: initial_first={:?} initial_last={:?}",before[0],before[13]);
 let before_pixels=app.draw().pixels.iter().filter(|&&c|c&0xffffff==0xa02030).count();println!("preserved-boundary App: before_visible_label_pixels={before_pixels}");
 let click=|a:&mut App,n:usize|{let c=a.page.controls.iter().find(|c|c.node==n).unwrap();let(x,y)=(c.x+12,a.content_top()+c.y+12-a.scroll);a.pointer_down(x,y,false);a.pointer_up(x,y);};
 click(&mut app,neighbor);app.paste("wrapping editor retained");let editor=|a:&App|{let c=&a.forms.controls[&neighbor];(c.value.text(),c.value.cursor,c.value.anchor,c.value.offset,c.dirty_value,c.owner)};let kept=editor(&app);click(&mut app,button);assert_eq!(app.document.title,"Wrapping changed","{}",app.scripting.as_ref().unwrap().report());
 let scene=|a:&mut App|{let glyphs=points(a);assert_eq!(glyphs.len(),14);let width=a.page.border_rects[label].unwrap().width;let columns=width/12;let canvas=a.draw();let rows=[14,17,17,31,17,17,17];
 for(k,(c,gx,gy,scale))in glyphs.iter().copied().enumerate(){assert_eq!(c,'A');assert!(columns>=12);let(expected_x,expected_y)=if k<2{(80+k as i32*12,0)}else{(80+(k as i32-2)*12,24)};assert_eq!((gx,gy-glyphs[0].2),(expected_x,expected_y),"preserved boundary before fragmented word");assert_eq!(scale,2);assert!(gx+12<=80+width);
 for y in 0..7{for x in 0..5{let pixel=canvas.pixels[(a.content_top()+gy+y*scale-a.scroll)as usize*canvas.width+(gx+x*scale)as usize]&0xffffff;assert_eq!(pixel,if rows[y as usize]&(1<<(4-x))!=0{0xa02030}else{0xffffff},"wrapped glyph{k}/{x}/{y}");}}
 }
 };
 scene(&mut app);let after_pixels=app.draw().pixels.iter().filter(|&&c|c&0xffffff==0xa02030).count();assert_eq!(after_pixels,14*72);println!("preserved-boundary App: after_visible_label_pixels={after_pixels} glyphs=14");
 for(width,height)in[(600,440),(640,360)]{app.resize(width,height+chrome);app.set_scroll(30);assert_eq!(app.scroll,30);scene(&mut app);assert_eq!(editor(&app),kept);let r=app.page.runs.iter().find(|r|app.document.nodes[link].children.contains(&r.node)&&!r.text.is_empty()).unwrap();let(x,y)=(r.x+1,app.content_top()+r.y+1-app.scroll);assert_eq!(app.page.link_node_at(r.x+1,r.y+1),Some(link));let(action,hit)=app.primary_anchor_down(x,y,false);assert!(matches!(action,PlatformAction::None));let hit=hit.unwrap();assert!(app.anchor_hit_valid(&hit,x,y,false,0));app.pointer_cancel();let mouse=crate::scripting::AnchorMouseInput{screen_x:x as f64,screen_y:y as f64,..Default::default()};assert!(matches!(app.activate_anchor(hit,x,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));}
 assert_eq!(app.document.title,"Wrapping link 2");assert_eq!(editor(&app),kept);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}

#[test]
fn identifier_boundary_actual_app_word_priority_pixels_input_links_scroll_resize_and_measurement(){
 struct Fixture(PathBuf);impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
 let fixture=Fixture(std::env::temp_dir().join(format!("chezcat-identifier-boundary-{}.html",std::process::id())));
 std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Wrapping ready</title><style>
 html,body{margin:0;padding:0;background:white;font-size:16px}
 #run{position:absolute;left:20px;top:20px;width:180px;height:32px}#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
 #label{position:absolute;left:80px;top:110px;width:25vw;line-height:24px;color:#a02030;overflow:hidden;overflow-wrap:normal;white-space:pre-wrap}
 #link{position:absolute;left:440px;top:110px}
 </style></head><body><button id=run type=button>Wrap identifier</button><form><input id=neighbor name=neighbor value=seed></form><div id=label>AA AAA_AA<span>AAAAAA</span></div><a id=link href=#destination>ZZZ</a><div id=destination style="height:2000px"></div><script>
 var links=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted wrapping link';e.preventDefault();links++;document.title='Wrapping link '+links;};
 document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'trusted wrapping control';var d=document.getElementById('label'),s=d.style,c=getComputedStyle(d);if(!('whiteSpace' in s)||!('whiteSpace' in c)){document.title='Wrapping missing';return;}s.whiteSpace='break-spaces';if(s.whiteSpace!=='break-spaces'||c.whiteSpace!=='break-spaces'||c.getPropertyValue('white-space')!=='break-spaces')throw 'native alias wrapping';document.title='Wrapping changed';};
 </script></body></html>"#).unwrap();
 let mut app=App::new();let chrome=app.height-app.viewport_height();app.resize(640,360+chrome);app.set_javascript_enabled(true);app.open(&fixture.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
 let id=|a:&App,name:&str|(0..a.document.nodes.len()).find(|&n|a.document.attr(n,"id")==Some(name)).unwrap();let label=id(&app,"label");let link=id(&app,"link");let neighbor=id(&app,"neighbor");let button=id(&app,"run");
 let signature=|a:&App|format!("{:?}|{:?}",a.page.border_rects,a.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
 for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}times.sort_unstable();println!("identifier-boundary App: median_us_per_3_reflows={} batches={times:?}",times[3]);
 let points=|a:&App|a.page.runs.iter().filter(|r|a.document.nodes[label].children.iter().any(|&n|n==r.node||a.document.nodes[n].children.contains(&r.node))).flat_map(|r|r.text.chars().enumerate().filter(|(_,c)|c.is_ascii_alphanumeric()||*c=='_').map(move|(i,c)|(c,r.x+r.character_x(i),r.y,r.scale))).collect::<Vec<_>>();
 let before=points(&app);assert_eq!(before.len(),14);println!("identifier-boundary App: initial_first={:?} initial_last={:?}",before[0],before[13]);
 let before_pixels=app.draw().pixels.iter().filter(|&&c|c&0xffffff==0xa02030).count();println!("identifier-boundary App: before_visible_label_pixels={before_pixels}");
 let click=|a:&mut App,n:usize|{let c=a.page.controls.iter().find(|c|c.node==n).unwrap();let(x,y)=(c.x+12,a.content_top()+c.y+12-a.scroll);a.pointer_down(x,y,false);a.pointer_up(x,y);};
 click(&mut app,neighbor);app.paste("wrapping editor retained");let editor=|a:&App|{let c=&a.forms.controls[&neighbor];(c.value.text(),c.value.cursor,c.value.anchor,c.value.offset,c.dirty_value,c.owner)};let kept=editor(&app);click(&mut app,button);assert_eq!(app.document.title,"Wrapping changed","{}",app.scripting.as_ref().unwrap().report());
 let scene=|a:&mut App|{let glyphs=points(a);assert_eq!(glyphs.len(),14);let width=a.page.border_rects[label].unwrap().width;let columns=width/12;let canvas=a.draw();let rows=[14,17,17,31,17,17,17];
 for(k,(c,gx,gy,scale))in glyphs.iter().copied().enumerate(){assert_eq!(c,if k==5{'_'}else{'A'});let rows=if c=='_'{[0,0,0,0,0,0,31]}else{rows};assert!(columns>=12);let(expected_x,expected_y)=if k<2{(80+k as i32*12,0)}else{(80+(k as i32-2)*12,24)};assert_eq!((gx,gy-glyphs[0].2),(expected_x,expected_y),"underscore identifier boundary before fragmented word");assert_eq!(scale,2);assert!(gx+12<=80+width);
 for y in 0..7{for x in 0..5{let pixel=canvas.pixels[(a.content_top()+gy+y*scale-a.scroll)as usize*canvas.width+(gx+x*scale)as usize]&0xffffff;assert_eq!(pixel,if rows[y as usize]&(1<<(4-x))!=0{0xa02030}else{0xffffff},"wrapped glyph{k}/{x}/{y}");}}
 }
 };
 scene(&mut app);let after_pixels=app.draw().pixels.iter().filter(|&&c|c&0xffffff==0xa02030).count();assert_eq!(after_pixels,13*72+20);println!("identifier-boundary App: after_visible_label_pixels={after_pixels} glyphs=14");
 for(width,height)in[(600,440),(640,360)]{app.resize(width,height+chrome);app.set_scroll(30);assert_eq!(app.scroll,30);scene(&mut app);assert_eq!(editor(&app),kept);let r=app.page.runs.iter().find(|r|app.document.nodes[link].children.contains(&r.node)&&!r.text.is_empty()).unwrap();let(x,y)=(r.x+1,app.content_top()+r.y+1-app.scroll);assert_eq!(app.page.link_node_at(r.x+1,r.y+1),Some(link));let(action,hit)=app.primary_anchor_down(x,y,false);assert!(matches!(action,PlatformAction::None));let hit=hit.unwrap();assert!(app.anchor_hit_valid(&hit,x,y,false,0));app.pointer_cancel();let mouse=crate::scripting::AnchorMouseInput{screen_x:x as f64,screen_y:y as f64,..Default::default()};assert!(matches!(app.activate_anchor(hit,x,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));}
 assert_eq!(app.document.title,"Wrapping link 2");assert_eq!(editor(&app),kept);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}

#[test]
fn ascii_al_boundary_actual_app_word_priority_pixels_input_links_scroll_resize_and_measurement(){
 struct Fixture(PathBuf);impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
 let fixture=Fixture(std::env::temp_dir().join(format!("chezcat-ascii-al-boundary-{}.html",std::process::id())));
 std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Wrapping ready</title><style>
 html,body{margin:0;padding:0;background:white;font-size:16px}
 #run{position:absolute;left:20px;top:20px;width:180px;height:32px}#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
 #label{position:absolute;left:80px;top:110px;width:25vw;line-height:24px;color:#a02030;overflow:hidden;overflow-wrap:normal;white-space:pre-wrap}
 #link{position:absolute;left:440px;top:110px}
 </style></head><body><button id=run type=button>Wrap label</button><form><input id=neighbor name=neighbor value=seed></form><div id=label>AA AAA@AA<span>AAAAAA</span></div><a id=link href=#destination>ZZZ</a><div id=destination style="height:2000px"></div><script>
 var links=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted wrapping link';e.preventDefault();links++;document.title='Wrapping link '+links;};
 document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'trusted wrapping control';var d=document.getElementById('label'),s=d.style,c=getComputedStyle(d);if(!('whiteSpace' in s)||!('whiteSpace' in c)){document.title='Wrapping missing';return;}s.whiteSpace='break-spaces';if(s.whiteSpace!=='break-spaces'||c.whiteSpace!=='break-spaces'||c.getPropertyValue('white-space')!=='break-spaces')throw 'native alias wrapping';document.title='Wrapping changed';};
 </script></body></html>"#).unwrap();
 let mut app=App::new();let chrome=app.height-app.viewport_height();app.resize(640,360+chrome);app.set_javascript_enabled(true);app.open(&fixture.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
 let id=|a:&App,name:&str|(0..a.document.nodes.len()).find(|&n|a.document.attr(n,"id")==Some(name)).unwrap();let label=id(&app,"label");let link=id(&app,"link");let neighbor=id(&app,"neighbor");let button=id(&app,"run");
 let signature=|a:&App|format!("{:?}|{:?}",a.page.border_rects,a.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
 for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}times.sort_unstable();println!("ascii-al-boundary App: median_us_per_3_reflows={} batches={times:?}",times[3]);
 let points=|a:&App|a.page.runs.iter().filter(|r|a.document.nodes[label].children.iter().any(|&n|n==r.node||a.document.nodes[n].children.contains(&r.node))).flat_map(|r|r.text.chars().enumerate().filter(|(_,c)|c.is_ascii_alphanumeric()||*c=='@').map(move|(i,c)|(c,r.x+r.character_x(i),r.y,r.scale))).collect::<Vec<_>>();
 let before=points(&app);assert_eq!(before.len(),14);println!("ascii-al-boundary App: initial_first={:?} initial_last={:?}",before[0],before[13]);
 let before_pixels=app.draw().pixels.iter().filter(|&&c|c&0xffffff==0xa02030).count();println!("ascii-al-boundary App: before_visible_label_pixels={before_pixels}");
 let click=|a:&mut App,n:usize|{let c=a.page.controls.iter().find(|c|c.node==n).unwrap();let(x,y)=(c.x+12,a.content_top()+c.y+12-a.scroll);a.pointer_down(x,y,false);a.pointer_up(x,y);};
 click(&mut app,neighbor);app.paste("wrapping editor retained");let editor=|a:&App|{let c=&a.forms.controls[&neighbor];(c.value.text(),c.value.cursor,c.value.anchor,c.value.offset,c.dirty_value,c.owner)};let kept=editor(&app);click(&mut app,button);assert_eq!(app.document.title,"Wrapping changed","{}",app.scripting.as_ref().unwrap().report());
 let scene=|a:&mut App|{let glyphs=points(a);assert_eq!(glyphs.len(),14);let width=a.page.border_rects[label].unwrap().width;let columns=width/12;let canvas=a.draw();let rows=[14,17,17,31,17,17,17];
 for(k,(c,gx,gy,scale))in glyphs.iter().copied().enumerate(){assert_eq!(c,if k==5{'@'}else{'A'});let rows=if c=='@'{[14,17,23,21,23,16,14]}else{rows};assert!(columns>=12);let(expected_x,expected_y)=if k<2{(80+k as i32*12,0)}else{(80+(k as i32-2)*12,24)};assert_eq!((gx,gy-glyphs[0].2),(expected_x,expected_y),"ASCII alphabetic symbol boundary before fragmented word");assert_eq!(scale,2);assert!(gx+12<=80+width);
 for y in 0..7{for x in 0..5{let pixel=canvas.pixels[(a.content_top()+gy+y*scale-a.scroll)as usize*canvas.width+(gx+x*scale)as usize]&0xffffff;assert_eq!(pixel,if rows[y as usize]&(1<<(4-x))!=0{0xa02030}else{0xffffff},"wrapped glyph{k}/{x}/{y}");}}
 }
 };
 scene(&mut app);let after_pixels=app.draw().pixels.iter().filter(|&&c|c&0xffffff==0xa02030).count();assert_eq!(after_pixels,13*72+80);println!("ascii-al-boundary App: after_visible_label_pixels={after_pixels} glyphs=14");
 for(width,height)in[(600,440),(640,360)]{app.resize(width,height+chrome);app.set_scroll(30);assert_eq!(app.scroll,30);scene(&mut app);assert_eq!(editor(&app),kept);let r=app.page.runs.iter().find(|r|app.document.nodes[link].children.contains(&r.node)&&!r.text.is_empty()).unwrap();let(x,y)=(r.x+1,app.content_top()+r.y+1-app.scroll);assert_eq!(app.page.link_node_at(r.x+1,r.y+1),Some(link));let(action,hit)=app.primary_anchor_down(x,y,false);assert!(matches!(action,PlatformAction::None));let hit=hit.unwrap();assert!(app.anchor_hit_valid(&hit,x,y,false,0));app.pointer_cancel();let mouse=crate::scripting::AnchorMouseInput{screen_x:x as f64,screen_y:y as f64,..Default::default()};assert!(matches!(app.activate_anchor(hit,x,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));}
 assert_eq!(app.document.title,"Wrapping link 2");assert_eq!(editor(&app),kept);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}

#[test]
fn latin1_boundary_actual_app_word_priority_pixels_input_links_scroll_resize_and_measurement(){
 struct Fixture(PathBuf);impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
 let fixture=Fixture(std::env::temp_dir().join(format!("chezcat-latin1-boundary-{}.html",std::process::id())));
 std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Wrapping ready</title><style>
 html,body{margin:0;padding:0;background:white;font-size:16px}
 #run{position:absolute;left:20px;top:20px;width:180px;height:32px}#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
 #label{position:absolute;left:80px;top:110px;width:25vw;line-height:24px;color:#a02030;overflow:hidden;overflow-wrap:normal;white-space:normal}
 #link{position:absolute;left:440px;top:110px}
 </style></head><body><button id=run type=button>Wrap label</button><form><input id=neighbor name=neighbor value=seed></form><div id=label>AA AAAéAA<span>AAAAAA</span></div><a id=link href=#destination>ZZZ</a><div id=destination style="height:2000px"></div><script>
 var links=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted wrapping link';e.preventDefault();links++;document.title='Wrapping link '+links;};
 document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'trusted wrapping control';var d=document.getElementById('label'),s=d.style,c=getComputedStyle(d);if(!('whiteSpace' in s)||!('whiteSpace' in c)){document.title='Wrapping missing';return;}s.whiteSpace='pre-line';if(s.whiteSpace!=='pre-line'||c.whiteSpace!=='pre-line'||c.getPropertyValue('white-space')!=='pre-line')throw 'native alias wrapping';document.title='Wrapping changed';};
 </script></body></html>"#).unwrap();
 let mut app=App::new();let chrome=app.height-app.viewport_height();app.resize(640,360+chrome);app.set_javascript_enabled(true);app.open(&fixture.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
 let id=|a:&App,name:&str|(0..a.document.nodes.len()).find(|&n|a.document.attr(n,"id")==Some(name)).unwrap();let label=id(&app,"label");let link=id(&app,"link");let neighbor=id(&app,"neighbor");let button=id(&app,"run");
 let signature=|a:&App|format!("{:?}|{:?}",a.page.border_rects,a.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
 for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}times.sort_unstable();println!("latin1-boundary App: median_us_per_3_reflows={} batches={times:?}",times[3]);
 let points=|a:&App|a.page.runs.iter().filter(|r|a.document.nodes[label].children.iter().any(|&n|n==r.node||a.document.nodes[n].children.contains(&r.node))).flat_map(|r|r.text.chars().enumerate().filter(|(_,c)|c.is_ascii_alphanumeric()||*c=='\u{e9}').map(move|(i,c)|(c,r.x+r.character_x(i),r.y,r.scale))).collect::<Vec<_>>();
 let before=points(&app);assert_eq!(before.len(),14);println!("latin1-boundary App: initial_first={:?} initial_last={:?}",before[0],before[13]);
 let before_pixels=app.draw().pixels.iter().filter(|&&c|c&0xffffff==0xa02030).count();println!("latin1-boundary App: before_visible_label_pixels={before_pixels}");
 let click=|a:&mut App,n:usize|{let c=a.page.controls.iter().find(|c|c.node==n).unwrap();let(x,y)=(c.x+12,a.content_top()+c.y+12-a.scroll);a.pointer_down(x,y,false);a.pointer_up(x,y);};
 click(&mut app,neighbor);app.paste("wrapping editor retained");let editor=|a:&App|{let c=&a.forms.controls[&neighbor];(c.value.text(),c.value.cursor,c.value.anchor,c.value.offset,c.dirty_value,c.owner)};let kept=editor(&app);click(&mut app,button);assert_eq!(app.document.title,"Wrapping changed","{}",app.scripting.as_ref().unwrap().report());
 let scene=|a:&mut App|{let glyphs=points(a);assert_eq!(glyphs.len(),14);let width=a.page.border_rects[label].unwrap().width;let columns=width/12;let canvas=a.draw();let rows=[14,17,17,31,17,17,17];
 for(k,(c,gx,gy,scale))in glyphs.iter().copied().enumerate(){assert_eq!(c,if k==5{'\u{e9}'}else{'A'});let rows=if c=='\u{e9}'{[2,4,14,17,31,16,14]}else{rows};assert!(columns>=12);let(expected_x,expected_y)=if k<2{(80+k as i32*12,0)}else{(80+(k as i32-2)*12,24)};assert_eq!((gx,gy-glyphs[0].2),(expected_x,expected_y),"Latin1 collapsed word boundary before fragmented word");assert_eq!(scale,2);assert!(gx+12<=80+width);
 for y in 0..7{for x in 0..5{let pixel=canvas.pixels[(a.content_top()+gy+y*scale-a.scroll)as usize*canvas.width+(gx+x*scale)as usize]&0xffffff;assert_eq!(pixel,if rows[y as usize]&(1<<(4-x))!=0{0xa02030}else{0xffffff},"wrapped glyph{k}/{x}/{y}");}}
 }
 };
 scene(&mut app);let after_pixels=app.draw().pixels.iter().filter(|&&c|c&0xffffff==0xa02030).count();assert_eq!(after_pixels,13*72+64);println!("latin1-boundary App: after_visible_label_pixels={after_pixels} glyphs=14");
 for(width,height)in[(600,440),(640,360)]{app.resize(width,height+chrome);app.set_scroll(30);assert_eq!(app.scroll,30);scene(&mut app);assert_eq!(editor(&app),kept);let r=app.page.runs.iter().find(|r|app.document.nodes[link].children.contains(&r.node)&&!r.text.is_empty()).unwrap();let(x,y)=(r.x+1,app.content_top()+r.y+1-app.scroll);assert_eq!(app.page.link_node_at(r.x+1,r.y+1),Some(link));let(action,hit)=app.primary_anchor_down(x,y,false);assert!(matches!(action,PlatformAction::None));let hit=hit.unwrap();assert!(app.anchor_hit_valid(&hit,x,y,false,0));app.pointer_cancel();let mouse=crate::scripting::AnchorMouseInput{screen_x:x as f64,screen_y:y as f64,..Default::default()};assert!(matches!(app.activate_anchor(hit,x,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));}
 assert_eq!(app.document.title,"Wrapping link 2");assert_eq!(editor(&app),kept);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}

#[test]
fn nbsp_boundary_actual_app_word_priority_pixels_input_links_scroll_resize_and_measurement(){
 struct Fixture(PathBuf);impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
 let fixture=Fixture(std::env::temp_dir().join(format!("chezcat-nbsp-boundary-{}.html",std::process::id())));
 std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Wrapping ready</title><style>
 html,body{margin:0;padding:0;background:white;font-size:16px}
 #run{position:absolute;left:20px;top:20px;width:180px;height:32px}#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
 #label{position:absolute;left:80px;top:110px;width:25vw;line-height:24px;color:#a02030;overflow:hidden;overflow-wrap:normal;white-space:normal}
 #link{position:absolute;left:440px;top:110px}
 </style></head><body><button id=run type=button>Wrap label</button><form><input id=neighbor name=neighbor value=seed></form><div id=label>AA AAA AA<span>AAAAAA</span></div><a id=link href=#destination>ZZZ</a><div id=destination style="height:2000px"></div><script>
 var links=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted wrapping link';e.preventDefault();links++;document.title='Wrapping link '+links;};
 document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'trusted wrapping control';var d=document.getElementById('label'),s=d.style,c=getComputedStyle(d);if(!('whiteSpace' in s)||!('whiteSpace' in c)){document.title='Wrapping missing';return;}s.whiteSpace='pre-line';if(s.whiteSpace!=='pre-line'||c.whiteSpace!=='pre-line'||c.getPropertyValue('white-space')!=='pre-line')throw 'native alias wrapping';document.title='Wrapping changed';};
 </script></body></html>"#).unwrap();
 let mut app=App::new();let chrome=app.height-app.viewport_height();app.resize(640,360+chrome);app.set_javascript_enabled(true);app.open(&fixture.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
 let id=|a:&App,name:&str|(0..a.document.nodes.len()).find(|&n|a.document.attr(n,"id")==Some(name)).unwrap();let label=id(&app,"label");let link=id(&app,"link");let neighbor=id(&app,"neighbor");let button=id(&app,"run");
 let signature=|a:&App|format!("{:?}|{:?}",a.page.border_rects,a.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
 for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}times.sort_unstable();println!("nbsp-boundary App: median_us_per_3_reflows={} batches={times:?}",times[3]);
 let points=|a:&App|a.page.runs.iter().filter(|r|a.document.nodes[label].children.iter().any(|&n|n==r.node||a.document.nodes[n].children.contains(&r.node))).flat_map(|r|r.text.chars().enumerate().filter(|(_,c)|c.is_ascii_alphanumeric()||*c=='\u{a0}').map(move|(i,c)|(c,r.x+r.character_x(i),r.y,r.scale))).collect::<Vec<_>>();
 let before=points(&app);assert_eq!(before.len(),14);println!("nbsp-boundary App: initial_first={:?} initial_last={:?}",before[0],before[13]);
 let before_pixels=app.draw().pixels.iter().filter(|&&c|c&0xffffff==0xa02030).count();println!("nbsp-boundary App: before_visible_label_pixels={before_pixels}");
 let click=|a:&mut App,n:usize|{let c=a.page.controls.iter().find(|c|c.node==n).unwrap();let(x,y)=(c.x+12,a.content_top()+c.y+12-a.scroll);a.pointer_down(x,y,false);a.pointer_up(x,y);};
 click(&mut app,neighbor);app.paste("wrapping editor retained");let editor=|a:&App|{let c=&a.forms.controls[&neighbor];(c.value.text(),c.value.cursor,c.value.anchor,c.value.offset,c.dirty_value,c.owner)};let kept=editor(&app);click(&mut app,button);assert_eq!(app.document.title,"Wrapping changed","{}",app.scripting.as_ref().unwrap().report());
 let scene=|a:&mut App|{let glyphs=points(a);assert_eq!(glyphs.len(),14);let width=a.page.border_rects[label].unwrap().width;let columns=width/12;let canvas=a.draw();let rows=[14,17,17,31,17,17,17];
 for(k,(c,gx,gy,scale))in glyphs.iter().copied().enumerate(){assert_eq!(c,if k==5{'\u{a0}'}else{'A'});let rows=if c=='\u{a0}'{[0;7]}else{rows};assert!(columns>=12);let(expected_x,expected_y)=if k<2{(80+k as i32*12,0)}else{(80+(k as i32-2)*12,24)};assert_eq!((gx,gy-glyphs[0].2),(expected_x,expected_y),"NBSP collapsed word boundary before fragmented word");assert_eq!(scale,2);assert!(gx+12<=80+width);
 for y in 0..7{for x in 0..5{let pixel=canvas.pixels[(a.content_top()+gy+y*scale-a.scroll)as usize*canvas.width+(gx+x*scale)as usize]&0xffffff;assert_eq!(pixel,if rows[y as usize]&(1<<(4-x))!=0{0xa02030}else{0xffffff},"wrapped glyph{k}/{x}/{y}");}}
 }
 };
 scene(&mut app);let after_pixels=app.draw().pixels.iter().filter(|&&c|c&0xffffff==0xa02030).count();assert_eq!(after_pixels,13*72);println!("nbsp-boundary App: after_visible_label_pixels={after_pixels} glyphs=14");
 for(width,height)in[(600,440),(640,360)]{app.resize(width,height+chrome);app.set_scroll(30);assert_eq!(app.scroll,30);scene(&mut app);assert_eq!(editor(&app),kept);let r=app.page.runs.iter().find(|r|app.document.nodes[link].children.contains(&r.node)&&!r.text.is_empty()).unwrap();let(x,y)=(r.x+1,app.content_top()+r.y+1-app.scroll);assert_eq!(app.page.link_node_at(r.x+1,r.y+1),Some(link));let(action,hit)=app.primary_anchor_down(x,y,false);assert!(matches!(action,PlatformAction::None));let hit=hit.unwrap();assert!(app.anchor_hit_valid(&hit,x,y,false,0));app.pointer_cancel();let mouse=crate::scripting::AnchorMouseInput{screen_x:x as f64,screen_y:y as f64,..Default::default()};assert!(matches!(app.activate_anchor(hit,x,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));}
 assert_eq!(app.document.title,"Wrapping link 2");assert_eq!(editor(&app),kept);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}

#[test]
fn preserved_latin1_boundary_actual_app_word_priority_pixels_input_links_scroll_resize_and_measurement(){
 struct Fixture(PathBuf);impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
 let fixture=Fixture(std::env::temp_dir().join(format!("chezcat-preserved-latin1-boundary-{}.html",std::process::id())));
 std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Wrapping ready</title><style>
 html,body{margin:0;padding:0;background:white;font-size:16px}
 #run{position:absolute;left:20px;top:20px;width:180px;height:32px}#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
 #label{position:absolute;left:80px;top:110px;width:25vw;line-height:24px;color:#a02030;overflow:hidden;overflow-wrap:normal;white-space:pre-wrap}
 #link{position:absolute;left:440px;top:110px}
 </style></head><body><button id=run type=button>Wrap label</button><form><input id=neighbor name=neighbor value=seed></form><div id=label>AA AAAéAA<span>AAAAAA</span></div><a id=link href=#destination>ZZZ</a><div id=destination style="height:2000px"></div><script>
 var links=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted wrapping link';e.preventDefault();links++;document.title='Wrapping link '+links;};
 document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'trusted wrapping control';var d=document.getElementById('label'),s=d.style,c=getComputedStyle(d);if(!('whiteSpace' in s)||!('whiteSpace' in c)){document.title='Wrapping missing';return;}s.whiteSpace='break-spaces';if(s.whiteSpace!=='break-spaces'||c.whiteSpace!=='break-spaces'||c.getPropertyValue('white-space')!=='break-spaces')throw 'native alias wrapping';document.title='Wrapping changed';};
 </script></body></html>"#).unwrap();
 let mut app=App::new();let chrome=app.height-app.viewport_height();app.resize(640,360+chrome);app.set_javascript_enabled(true);app.open(&fixture.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
 let id=|a:&App,name:&str|(0..a.document.nodes.len()).find(|&n|a.document.attr(n,"id")==Some(name)).unwrap();let label=id(&app,"label");let link=id(&app,"link");let neighbor=id(&app,"neighbor");let button=id(&app,"run");
 let signature=|a:&App|format!("{:?}|{:?}",a.page.border_rects,a.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
 for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}times.sort_unstable();println!("preserved-latin1-boundary App: median_us_per_3_reflows={} batches={times:?}",times[3]);
 let points=|a:&App|a.page.runs.iter().filter(|r|a.document.nodes[label].children.iter().any(|&n|n==r.node||a.document.nodes[n].children.contains(&r.node))).flat_map(|r|r.text.chars().enumerate().filter(|(_,c)|c.is_ascii_alphanumeric()||*c=='\u{e9}').map(move|(i,c)|(c,r.x+r.character_x(i),r.y,r.scale))).collect::<Vec<_>>();
 let before=points(&app);assert_eq!(before.len(),14);println!("preserved-latin1-boundary App: initial_first={:?} initial_last={:?}",before[0],before[13]);
 let before_pixels=app.draw().pixels.iter().filter(|&&c|c&0xffffff==0xa02030).count();println!("preserved-latin1-boundary App: before_visible_label_pixels={before_pixels}");
 let click=|a:&mut App,n:usize|{let c=a.page.controls.iter().find(|c|c.node==n).unwrap();let(x,y)=(c.x+12,a.content_top()+c.y+12-a.scroll);a.pointer_down(x,y,false);a.pointer_up(x,y);};
 click(&mut app,neighbor);app.paste("wrapping editor retained");let editor=|a:&App|{let c=&a.forms.controls[&neighbor];(c.value.text(),c.value.cursor,c.value.anchor,c.value.offset,c.dirty_value,c.owner)};let kept=editor(&app);click(&mut app,button);assert_eq!(app.document.title,"Wrapping changed","{}",app.scripting.as_ref().unwrap().report());
 let scene=|a:&mut App|{let glyphs=points(a);assert_eq!(glyphs.len(),14);let width=a.page.border_rects[label].unwrap().width;let columns=width/12;let canvas=a.draw();let rows=[14,17,17,31,17,17,17];
 for(k,(c,gx,gy,scale))in glyphs.iter().copied().enumerate(){assert_eq!(c,if k==5{'\u{e9}'}else{'A'});let rows=if c=='\u{e9}'{[2,4,14,17,31,16,14]}else{rows};assert!(columns>=12);let(expected_x,expected_y)=if k<2{(80+k as i32*12,0)}else{(80+(k as i32-2)*12,24)};assert_eq!((gx,gy-glyphs[0].2),(expected_x,expected_y),"Preserved Latin-1 word boundary before fragmented word");assert_eq!(scale,2);assert!(gx+12<=80+width);
 for y in 0..7{for x in 0..5{let pixel=canvas.pixels[(a.content_top()+gy+y*scale-a.scroll)as usize*canvas.width+(gx+x*scale)as usize]&0xffffff;assert_eq!(pixel,if rows[y as usize]&(1<<(4-x))!=0{0xa02030}else{0xffffff},"wrapped glyph{k}/{x}/{y}");}}
 }
 };
 scene(&mut app);let after_pixels=app.draw().pixels.iter().filter(|&&c|c&0xffffff==0xa02030).count();assert_eq!(after_pixels,13*72+64);println!("preserved-latin1-boundary App: after_visible_label_pixels={after_pixels} glyphs=14");
 for(width,height)in[(600,440),(640,360)]{app.resize(width,height+chrome);app.set_scroll(30);assert_eq!(app.scroll,30);scene(&mut app);assert_eq!(editor(&app),kept);let r=app.page.runs.iter().find(|r|app.document.nodes[link].children.contains(&r.node)&&!r.text.is_empty()).unwrap();let(x,y)=(r.x+1,app.content_top()+r.y+1-app.scroll);assert_eq!(app.page.link_node_at(r.x+1,r.y+1),Some(link));let(action,hit)=app.primary_anchor_down(x,y,false);assert!(matches!(action,PlatformAction::None));let hit=hit.unwrap();assert!(app.anchor_hit_valid(&hit,x,y,false,0));app.pointer_cancel();let mouse=crate::scripting::AnchorMouseInput{screen_x:x as f64,screen_y:y as f64,..Default::default()};assert!(matches!(app.activate_anchor(hit,x,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));}
 assert_eq!(app.document.title,"Wrapping link 2");assert_eq!(editor(&app),kept);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}

#[test]
fn quote_boundary_actual_app_collapsed_word_priority_pixels_input_links_scroll_resize_and_measurement(){
 struct Fixture(PathBuf);impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
 let fixture=Fixture(std::env::temp_dir().join(format!("chezcat-quote-collapsed-boundary-{}.html",std::process::id())));
 std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Wrapping ready</title><style>
 html,body{margin:0;padding:0;background:white;font-size:16px}
 #run{position:absolute;left:20px;top:20px;width:180px;height:32px}#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
 #label{position:absolute;left:80px;top:110px;width:25vw;line-height:24px;color:#a02030;overflow:hidden;overflow-wrap:normal;white-space:normal}
 #link{position:absolute;left:440px;top:110px}
 </style></head><body><button id=run type=button>Wrap label</button><form><input id=neighbor name=neighbor value=seed></form><div id=label>AA AAA'AA<span>AAAAAA</span></div><a id=link href=#destination>ZZZ</a><div id=destination style="height:2000px"></div><script>
 var links=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted wrapping link';e.preventDefault();links++;document.title='Wrapping link '+links;};
 document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'trusted wrapping control';var d=document.getElementById('label'),s=d.style,c=getComputedStyle(d);if(!('whiteSpace' in s)||!('whiteSpace' in c)){document.title='Wrapping missing';return;}s.whiteSpace='pre-line';if(s.whiteSpace!=='pre-line'||c.whiteSpace!=='pre-line'||c.getPropertyValue('white-space')!=='pre-line')throw 'native alias wrapping';document.title='Wrapping changed';};
 </script></body></html>"#).unwrap();
 let mut app=App::new();let chrome=app.height-app.viewport_height();app.resize(640,360+chrome);app.set_javascript_enabled(true);app.open(&fixture.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
 let id=|a:&App,name:&str|(0..a.document.nodes.len()).find(|&n|a.document.attr(n,"id")==Some(name)).unwrap();let label=id(&app,"label");let link=id(&app,"link");let neighbor=id(&app,"neighbor");let button=id(&app,"run");
 let signature=|a:&App|format!("{:?}|{:?}",a.page.border_rects,a.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
 for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}times.sort_unstable();println!("quote-collapsed-boundary App: median_us_per_3_reflows={} batches={times:?}",times[3]);
 let points=|a:&App|a.page.runs.iter().filter(|r|a.document.nodes[label].children.iter().any(|&n|n==r.node||a.document.nodes[n].children.contains(&r.node))).flat_map(|r|r.text.chars().enumerate().filter(|(_,c)|c.is_ascii_alphanumeric()||*c=='\u{27}').map(move|(i,c)|(c,r.x+r.character_x(i),r.y,r.scale))).collect::<Vec<_>>();
 let before=points(&app);assert_eq!(before.len(),14);println!("quote-collapsed-boundary App: initial_first={:?} initial_last={:?}",before[0],before[13]);
 let before_pixels=app.draw().pixels.iter().filter(|&&c|c&0xffffff==0xa02030).count();println!("quote-collapsed-boundary App: before_visible_label_pixels={before_pixels}");
 let click=|a:&mut App,n:usize|{let c=a.page.controls.iter().find(|c|c.node==n).unwrap();let(x,y)=(c.x+12,a.content_top()+c.y+12-a.scroll);a.pointer_down(x,y,false);a.pointer_up(x,y);};
 click(&mut app,neighbor);app.paste("wrapping editor retained");let editor=|a:&App|{let c=&a.forms.controls[&neighbor];(c.value.text(),c.value.cursor,c.value.anchor,c.value.offset,c.dirty_value,c.owner)};let kept=editor(&app);click(&mut app,button);assert_eq!(app.document.title,"Wrapping changed","{}",app.scripting.as_ref().unwrap().report());
 let scene=|a:&mut App|{let glyphs=points(a);assert_eq!(glyphs.len(),14);let width=a.page.border_rects[label].unwrap().width;let columns=width/12;let canvas=a.draw();let rows=[14,17,17,31,17,17,17];
 for(k,(c,gx,gy,scale))in glyphs.iter().copied().enumerate(){assert_eq!(c,if k==5{'\u{27}'}else{'A'});let rows=if c=='\u{27}'{[4,4,2,0,0,0,0]}else{rows};assert!(columns>=12);let(expected_x,expected_y)=if k<2{(80+k as i32*12,0)}else{(80+(k as i32-2)*12,24)};assert_eq!((gx,gy-glyphs[0].2),(expected_x,expected_y),"Quoted word boundary before fragmented word");assert_eq!(scale,2);assert!(gx+12<=80+width);
 for y in 0..7{for x in 0..5{let pixel=canvas.pixels[(a.content_top()+gy+y*scale-a.scroll)as usize*canvas.width+(gx+x*scale)as usize]&0xffffff;assert_eq!(pixel,if rows[y as usize]&(1<<(4-x))!=0{0xa02030}else{0xffffff},"wrapped glyph{k}/{x}/{y}");}}
 }
 };
 scene(&mut app);let after_pixels=app.draw().pixels.iter().filter(|&&c|c&0xffffff==0xa02030).count();assert_eq!(after_pixels,13*72+12);println!("quote-collapsed-boundary App: after_visible_label_pixels={after_pixels} glyphs=14");
 for(width,height)in[(600,440),(640,360)]{app.resize(width,height+chrome);app.set_scroll(30);assert_eq!(app.scroll,30);scene(&mut app);assert_eq!(editor(&app),kept);let r=app.page.runs.iter().find(|r|app.document.nodes[link].children.contains(&r.node)&&!r.text.is_empty()).unwrap();let(x,y)=(r.x+1,app.content_top()+r.y+1-app.scroll);assert_eq!(app.page.link_node_at(r.x+1,r.y+1),Some(link));let(action,hit)=app.primary_anchor_down(x,y,false);assert!(matches!(action,PlatformAction::None));let hit=hit.unwrap();assert!(app.anchor_hit_valid(&hit,x,y,false,0));app.pointer_cancel();let mouse=crate::scripting::AnchorMouseInput{screen_x:x as f64,screen_y:y as f64,..Default::default()};assert!(matches!(app.activate_anchor(hit,x,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));}
 assert_eq!(app.document.title,"Wrapping link 2");assert_eq!(editor(&app),kept);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}

#[test]
fn quote_boundary_actual_app_preserved_word_priority_pixels_input_links_scroll_resize_and_measurement(){
 struct Fixture(PathBuf);impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
 let fixture=Fixture(std::env::temp_dir().join(format!("chezcat-quote-preserved-boundary-{}.html",std::process::id())));
 std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Wrapping ready</title><style>
 html,body{margin:0;padding:0;background:white;font-size:16px}
 #run{position:absolute;left:20px;top:20px;width:180px;height:32px}#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
 #label{position:absolute;left:80px;top:110px;width:25vw;line-height:24px;color:#a02030;overflow:hidden;overflow-wrap:normal;white-space:pre-wrap}
 #link{position:absolute;left:440px;top:110px}
 </style></head><body><button id=run type=button>Wrap label</button><form><input id=neighbor name=neighbor value=seed></form><div id=label>AA AAA'AA<span>AAAAAA</span></div><a id=link href=#destination>ZZZ</a><div id=destination style="height:2000px"></div><script>
 var links=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted wrapping link';e.preventDefault();links++;document.title='Wrapping link '+links;};
 document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'trusted wrapping control';var d=document.getElementById('label'),s=d.style,c=getComputedStyle(d);if(!('whiteSpace' in s)||!('whiteSpace' in c)){document.title='Wrapping missing';return;}s.whiteSpace='break-spaces';if(s.whiteSpace!=='break-spaces'||c.whiteSpace!=='break-spaces'||c.getPropertyValue('white-space')!=='break-spaces')throw 'native alias wrapping';document.title='Wrapping changed';};
 </script></body></html>"#).unwrap();
 let mut app=App::new();let chrome=app.height-app.viewport_height();app.resize(640,360+chrome);app.set_javascript_enabled(true);app.open(&fixture.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
 let id=|a:&App,name:&str|(0..a.document.nodes.len()).find(|&n|a.document.attr(n,"id")==Some(name)).unwrap();let label=id(&app,"label");let link=id(&app,"link");let neighbor=id(&app,"neighbor");let button=id(&app,"run");
 let signature=|a:&App|format!("{:?}|{:?}",a.page.border_rects,a.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
 for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}times.sort_unstable();println!("quote-preserved-boundary App: median_us_per_3_reflows={} batches={times:?}",times[3]);
 let points=|a:&App|a.page.runs.iter().filter(|r|a.document.nodes[label].children.iter().any(|&n|n==r.node||a.document.nodes[n].children.contains(&r.node))).flat_map(|r|r.text.chars().enumerate().filter(|(_,c)|c.is_ascii_alphanumeric()||*c=='\u{27}').map(move|(i,c)|(c,r.x+r.character_x(i),r.y,r.scale))).collect::<Vec<_>>();
 let before=points(&app);assert_eq!(before.len(),14);println!("quote-preserved-boundary App: initial_first={:?} initial_last={:?}",before[0],before[13]);
 let before_pixels=app.draw().pixels.iter().filter(|&&c|c&0xffffff==0xa02030).count();println!("quote-preserved-boundary App: before_visible_label_pixels={before_pixels}");
 let click=|a:&mut App,n:usize|{let c=a.page.controls.iter().find(|c|c.node==n).unwrap();let(x,y)=(c.x+12,a.content_top()+c.y+12-a.scroll);a.pointer_down(x,y,false);a.pointer_up(x,y);};
 click(&mut app,neighbor);app.paste("wrapping editor retained");let editor=|a:&App|{let c=&a.forms.controls[&neighbor];(c.value.text(),c.value.cursor,c.value.anchor,c.value.offset,c.dirty_value,c.owner)};let kept=editor(&app);click(&mut app,button);assert_eq!(app.document.title,"Wrapping changed","{}",app.scripting.as_ref().unwrap().report());
 let scene=|a:&mut App|{let glyphs=points(a);assert_eq!(glyphs.len(),14);let width=a.page.border_rects[label].unwrap().width;let columns=width/12;let canvas=a.draw();let rows=[14,17,17,31,17,17,17];
 for(k,(c,gx,gy,scale))in glyphs.iter().copied().enumerate(){assert_eq!(c,if k==5{'\u{27}'}else{'A'});let rows=if c=='\u{27}'{[4,4,2,0,0,0,0]}else{rows};assert!(columns>=12);let(expected_x,expected_y)=if k<2{(80+k as i32*12,0)}else{(80+(k as i32-2)*12,24)};assert_eq!((gx,gy-glyphs[0].2),(expected_x,expected_y),"Quoted word boundary before fragmented word");assert_eq!(scale,2);assert!(gx+12<=80+width);
 for y in 0..7{for x in 0..5{let pixel=canvas.pixels[(a.content_top()+gy+y*scale-a.scroll)as usize*canvas.width+(gx+x*scale)as usize]&0xffffff;assert_eq!(pixel,if rows[y as usize]&(1<<(4-x))!=0{0xa02030}else{0xffffff},"wrapped glyph{k}/{x}/{y}");}}
 }
 };
 scene(&mut app);let after_pixels=app.draw().pixels.iter().filter(|&&c|c&0xffffff==0xa02030).count();assert_eq!(after_pixels,13*72+12);println!("quote-preserved-boundary App: after_visible_label_pixels={after_pixels} glyphs=14");
 for(width,height)in[(600,440),(640,360)]{app.resize(width,height+chrome);app.set_scroll(30);assert_eq!(app.scroll,30);scene(&mut app);assert_eq!(editor(&app),kept);let r=app.page.runs.iter().find(|r|app.document.nodes[link].children.contains(&r.node)&&!r.text.is_empty()).unwrap();let(x,y)=(r.x+1,app.content_top()+r.y+1-app.scroll);assert_eq!(app.page.link_node_at(r.x+1,r.y+1),Some(link));let(action,hit)=app.primary_anchor_down(x,y,false);assert!(matches!(action,PlatformAction::None));let hit=hit.unwrap();assert!(app.anchor_hit_valid(&hit,x,y,false,0));app.pointer_cancel();let mouse=crate::scripting::AnchorMouseInput{screen_x:x as f64,screen_y:y as f64,..Default::default()};assert!(matches!(app.activate_anchor(hit,x,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));}
 assert_eq!(app.document.title,"Wrapping link 2");assert_eq!(editor(&app),kept);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}

#[test]
fn latin1_symbol_boundary_actual_app_collapsed_word_priority_pixels_input_links_scroll_resize_and_measurement(){
 struct Fixture(PathBuf);impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
 let fixture=Fixture(std::env::temp_dir().join(format!("chezcat-latin1-symbol-collapsed-boundary-{}.html",std::process::id())));
 std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Wrapping ready</title><style>
 html,body{margin:0;padding:0;background:white;font-size:16px}
 #run{position:absolute;left:20px;top:20px;width:180px;height:32px}#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
 #label{position:absolute;left:80px;top:110px;width:25vw;line-height:24px;color:#a02030;overflow:hidden;overflow-wrap:normal;white-space:normal}
 #link{position:absolute;left:440px;top:110px}
 </style></head><body><button id=run type=button>Wrap label</button><form><input id=neighbor name=neighbor value=seed></form><div id=label>AA AAAµAA<span>AAAAAA</span></div><a id=link href=#destination>ZZZ</a><div id=destination style="height:2000px"></div><script>
 var links=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted wrapping link';e.preventDefault();links++;document.title='Wrapping link '+links;};
 document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'trusted wrapping control';var d=document.getElementById('label'),s=d.style,c=getComputedStyle(d);if(!('whiteSpace' in s)||!('whiteSpace' in c)){document.title='Wrapping missing';return;}s.whiteSpace='pre-line';if(s.whiteSpace!=='pre-line'||c.whiteSpace!=='pre-line'||c.getPropertyValue('white-space')!=='pre-line')throw 'native alias wrapping';document.title='Wrapping changed';};
 </script></body></html>"#).unwrap();
 let mut app=App::new();let chrome=app.height-app.viewport_height();app.resize(640,360+chrome);app.set_javascript_enabled(true);app.open(&fixture.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
 let id=|a:&App,name:&str|(0..a.document.nodes.len()).find(|&n|a.document.attr(n,"id")==Some(name)).unwrap();let label=id(&app,"label");let link=id(&app,"link");let neighbor=id(&app,"neighbor");let button=id(&app,"run");
 let signature=|a:&App|format!("{:?}|{:?}",a.page.border_rects,a.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
 for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}times.sort_unstable();println!("latin1-symbol-collapsed-boundary App: median_us_per_3_reflows={} batches={times:?}",times[3]);
 let points=|a:&App|a.page.runs.iter().filter(|r|a.document.nodes[label].children.iter().any(|&n|n==r.node||a.document.nodes[n].children.contains(&r.node))).flat_map(|r|r.text.chars().enumerate().filter(|(_,c)|c.is_ascii_alphanumeric()||*c=='\u{b5}').map(move|(i,c)|(c,r.x+r.character_x(i),r.y,r.scale))).collect::<Vec<_>>();
 let before=points(&app);assert_eq!(before.len(),14);println!("latin1-symbol-collapsed-boundary App: initial_first={:?} initial_last={:?}",before[0],before[13]);
 let before_pixels=app.draw().pixels.iter().filter(|&&c|c&0xffffff==0xa02030).count();println!("latin1-symbol-collapsed-boundary App: before_visible_label_pixels={before_pixels}");
 let click=|a:&mut App,n:usize|{let c=a.page.controls.iter().find(|c|c.node==n).unwrap();let(x,y)=(c.x+12,a.content_top()+c.y+12-a.scroll);a.pointer_down(x,y,false);a.pointer_up(x,y);};
 click(&mut app,neighbor);app.paste("wrapping editor retained");let editor=|a:&App|{let c=&a.forms.controls[&neighbor];(c.value.text(),c.value.cursor,c.value.anchor,c.value.offset,c.dirty_value,c.owner)};let kept=editor(&app);click(&mut app,button);assert_eq!(app.document.title,"Wrapping changed","{}",app.scripting.as_ref().unwrap().report());
 let scene=|a:&mut App|{let glyphs=points(a);assert_eq!(glyphs.len(),14);let width=a.page.border_rects[label].unwrap().width;let columns=width/12;let canvas=a.draw();let rows=[14,17,17,31,17,17,17];
 for(k,(c,gx,gy,scale))in glyphs.iter().copied().enumerate(){assert_eq!(c,if k==5{'\u{b5}'}else{'A'});let rows=if c=='\u{b5}'{[0,0,17,17,19,29,16]}else{rows};assert!(columns>=12);let(expected_x,expected_y)=if k<2{(80+k as i32*12,0)}else{(80+(k as i32-2)*12,24)};assert_eq!((gx,gy-glyphs[0].2),(expected_x,expected_y),"Latin1 AL symbol word boundary before fragmented word");assert_eq!(scale,2);assert!(gx+12<=80+width);
 for y in 0..7{for x in 0..5{let pixel=canvas.pixels[(a.content_top()+gy+y*scale-a.scroll)as usize*canvas.width+(gx+x*scale)as usize]&0xffffff;assert_eq!(pixel,if rows[y as usize]&(1<<(4-x))!=0{0xa02030}else{0xffffff},"wrapped glyph{k}/{x}/{y}");}}
 }
 };
 scene(&mut app);let after_pixels=app.draw().pixels.iter().filter(|&&c|c&0xffffff==0xa02030).count();assert_eq!(after_pixels,13*72+48);println!("latin1-symbol-collapsed-boundary App: after_visible_label_pixels={after_pixels} glyphs=14");
 for(width,height)in[(600,440),(640,360)]{app.resize(width,height+chrome);app.set_scroll(30);assert_eq!(app.scroll,30);scene(&mut app);assert_eq!(editor(&app),kept);let r=app.page.runs.iter().find(|r|app.document.nodes[link].children.contains(&r.node)&&!r.text.is_empty()).unwrap();let(x,y)=(r.x+1,app.content_top()+r.y+1-app.scroll);assert_eq!(app.page.link_node_at(r.x+1,r.y+1),Some(link));let(action,hit)=app.primary_anchor_down(x,y,false);assert!(matches!(action,PlatformAction::None));let hit=hit.unwrap();assert!(app.anchor_hit_valid(&hit,x,y,false,0));app.pointer_cancel();let mouse=crate::scripting::AnchorMouseInput{screen_x:x as f64,screen_y:y as f64,..Default::default()};assert!(matches!(app.activate_anchor(hit,x,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));}
 assert_eq!(app.document.title,"Wrapping link 2");assert_eq!(editor(&app),kept);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}

#[test]
fn latin1_symbol_boundary_actual_app_preserved_word_priority_pixels_input_links_scroll_resize_and_measurement(){
 struct Fixture(PathBuf);impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
 let fixture=Fixture(std::env::temp_dir().join(format!("chezcat-latin1-symbol-preserved-boundary-{}.html",std::process::id())));
 std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Wrapping ready</title><style>
 html,body{margin:0;padding:0;background:white;font-size:16px}
 #run{position:absolute;left:20px;top:20px;width:180px;height:32px}#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
 #label{position:absolute;left:80px;top:110px;width:25vw;line-height:24px;color:#a02030;overflow:hidden;overflow-wrap:normal;white-space:pre-wrap}
 #link{position:absolute;left:440px;top:110px}
 </style></head><body><button id=run type=button>Wrap label</button><form><input id=neighbor name=neighbor value=seed></form><div id=label>AA AAA®AA<span>AAAAAA</span></div><a id=link href=#destination>ZZZ</a><div id=destination style="height:2000px"></div><script>
 var links=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted wrapping link';e.preventDefault();links++;document.title='Wrapping link '+links;};
 document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'trusted wrapping control';var d=document.getElementById('label'),s=d.style,c=getComputedStyle(d);if(!('whiteSpace' in s)||!('whiteSpace' in c)){document.title='Wrapping missing';return;}s.whiteSpace='break-spaces';if(s.whiteSpace!=='break-spaces'||c.whiteSpace!=='break-spaces'||c.getPropertyValue('white-space')!=='break-spaces')throw 'native alias wrapping';document.title='Wrapping changed';};
 </script></body></html>"#).unwrap();
 let mut app=App::new();let chrome=app.height-app.viewport_height();app.resize(640,360+chrome);app.set_javascript_enabled(true);app.open(&fixture.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
 let id=|a:&App,name:&str|(0..a.document.nodes.len()).find(|&n|a.document.attr(n,"id")==Some(name)).unwrap();let label=id(&app,"label");let link=id(&app,"link");let neighbor=id(&app,"neighbor");let button=id(&app,"run");
 let signature=|a:&App|format!("{:?}|{:?}",a.page.border_rects,a.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
 for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}times.sort_unstable();println!("latin1-symbol-preserved-boundary App: median_us_per_3_reflows={} batches={times:?}",times[3]);
 let points=|a:&App|a.page.runs.iter().filter(|r|a.document.nodes[label].children.iter().any(|&n|n==r.node||a.document.nodes[n].children.contains(&r.node))).flat_map(|r|r.text.chars().enumerate().filter(|(_,c)|c.is_ascii_alphanumeric()||*c=='\u{ae}').map(move|(i,c)|(c,r.x+r.character_x(i),r.y,r.scale))).collect::<Vec<_>>();
 let before=points(&app);assert_eq!(before.len(),14);println!("latin1-symbol-preserved-boundary App: initial_first={:?} initial_last={:?}",before[0],before[13]);
 let before_pixels=app.draw().pixels.iter().filter(|&&c|c&0xffffff==0xa02030).count();println!("latin1-symbol-preserved-boundary App: before_visible_label_pixels={before_pixels}");
 let click=|a:&mut App,n:usize|{let c=a.page.controls.iter().find(|c|c.node==n).unwrap();let(x,y)=(c.x+12,a.content_top()+c.y+12-a.scroll);a.pointer_down(x,y,false);a.pointer_up(x,y);};
 click(&mut app,neighbor);app.paste("wrapping editor retained");let editor=|a:&App|{let c=&a.forms.controls[&neighbor];(c.value.text(),c.value.cursor,c.value.anchor,c.value.offset,c.dirty_value,c.owner)};let kept=editor(&app);click(&mut app,button);assert_eq!(app.document.title,"Wrapping changed","{}",app.scripting.as_ref().unwrap().report());
 let scene=|a:&mut App|{let glyphs=points(a);assert_eq!(glyphs.len(),14);let width=a.page.border_rects[label].unwrap().width;let columns=width/12;let canvas=a.draw();let rows=[14,17,17,31,17,17,17];
 for(k,(c,gx,gy,scale))in glyphs.iter().copied().enumerate(){assert_eq!(c,if k==5{'\u{ae}'}else{'A'});let rows=if c=='\u{ae}'{[14,17,29,27,27,17,14]}else{rows};assert!(columns>=12);let(expected_x,expected_y)=if k<2{(80+k as i32*12,0)}else{(80+(k as i32-2)*12,24)};assert_eq!((gx,gy-glyphs[0].2),(expected_x,expected_y),"Latin1 AL symbol word boundary before fragmented word");assert_eq!(scale,2);assert!(gx+12<=80+width);
 for y in 0..7{for x in 0..5{let pixel=canvas.pixels[(a.content_top()+gy+y*scale-a.scroll)as usize*canvas.width+(gx+x*scale)as usize]&0xffffff;assert_eq!(pixel,if rows[y as usize]&(1<<(4-x))!=0{0xa02030}else{0xffffff},"wrapped glyph{k}/{x}/{y}");}}
 }
 };
 scene(&mut app);let after_pixels=app.draw().pixels.iter().filter(|&&c|c&0xffffff==0xa02030).count();assert_eq!(after_pixels,13*72+88);println!("latin1-symbol-preserved-boundary App: after_visible_label_pixels={after_pixels} glyphs=14");
 for(width,height)in[(600,440),(640,360)]{app.resize(width,height+chrome);app.set_scroll(30);assert_eq!(app.scroll,30);scene(&mut app);assert_eq!(editor(&app),kept);let r=app.page.runs.iter().find(|r|app.document.nodes[link].children.contains(&r.node)&&!r.text.is_empty()).unwrap();let(x,y)=(r.x+1,app.content_top()+r.y+1-app.scroll);assert_eq!(app.page.link_node_at(r.x+1,r.y+1),Some(link));let(action,hit)=app.primary_anchor_down(x,y,false);assert!(matches!(action,PlatformAction::None));let hit=hit.unwrap();assert!(app.anchor_hit_valid(&hit,x,y,false,0));app.pointer_cancel();let mouse=crate::scripting::AnchorMouseInput{screen_x:x as f64,screen_y:y as f64,..Default::default()};assert!(matches!(app.activate_anchor(hit,x,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));}
 assert_eq!(app.document.title,"Wrapping link 2");assert_eq!(editor(&app),kept);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}

#[test]
fn latin1_ambiguous_boundary_actual_app_collapsed_word_priority_pixels_input_links_scroll_resize_and_measurement(){
 struct Fixture(PathBuf);impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
 let fixture=Fixture(std::env::temp_dir().join(format!("chezcat-latin1-ambiguous-collapsed-boundary-{}.html",std::process::id())));
 std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Wrapping ready</title><style>
 html,body{margin:0;padding:0;background:white;font-size:16px}
 #run{position:absolute;left:20px;top:20px;width:180px;height:32px}#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
 #label{position:absolute;left:80px;top:110px;width:25vw;line-height:24px;color:#a02030;overflow:hidden;overflow-wrap:normal;white-space:normal}
 #link{position:absolute;left:440px;top:110px}
 </style></head><body><button id=run type=button>Wrap label</button><form><input id=neighbor name=neighbor value=seed></form><div id=label>AA AAA½AA<span>AAAAAA</span></div><a id=link href=#destination>ZZZ</a><div id=destination style="height:2000px"></div><script>
 var links=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted wrapping link';e.preventDefault();links++;document.title='Wrapping link '+links;};
 document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'trusted wrapping control';var d=document.getElementById('label'),s=d.style,c=getComputedStyle(d);if(!('whiteSpace' in s)||!('whiteSpace' in c)){document.title='Wrapping missing';return;}s.whiteSpace='pre-line';if(s.whiteSpace!=='pre-line'||c.whiteSpace!=='pre-line'||c.getPropertyValue('white-space')!=='pre-line')throw 'native alias wrapping';document.title='Wrapping changed';};
 </script></body></html>"#).unwrap();
 let mut app=App::new();let chrome=app.height-app.viewport_height();app.resize(640,360+chrome);app.set_javascript_enabled(true);app.open(&fixture.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
 let id=|a:&App,name:&str|(0..a.document.nodes.len()).find(|&n|a.document.attr(n,"id")==Some(name)).unwrap();let label=id(&app,"label");let link=id(&app,"link");let neighbor=id(&app,"neighbor");let button=id(&app,"run");
 let signature=|a:&App|format!("{:?}|{:?}",a.page.border_rects,a.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
 for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}times.sort_unstable();println!("latin1-ambiguous-collapsed-boundary App: median_us_per_3_reflows={} batches={times:?}",times[3]);
 let points=|a:&App|a.page.runs.iter().filter(|r|a.document.nodes[label].children.iter().any(|&n|n==r.node||a.document.nodes[n].children.contains(&r.node))).flat_map(|r|r.text.chars().enumerate().filter(|(_,c)|c.is_ascii_alphanumeric()||*c=='\u{bd}').map(move|(i,c)|(c,r.x+r.character_x(i),r.y,r.scale))).collect::<Vec<_>>();
 let before=points(&app);assert_eq!(before.len(),14);println!("latin1-ambiguous-collapsed-boundary App: initial_first={:?} initial_last={:?}",before[0],before[13]);
 let before_pixels=app.draw().pixels.iter().filter(|&&c|c&0xffffff==0xa02030).count();println!("latin1-ambiguous-collapsed-boundary App: before_visible_label_pixels={before_pixels}");
 let click=|a:&mut App,n:usize|{let c=a.page.controls.iter().find(|c|c.node==n).unwrap();let(x,y)=(c.x+12,a.content_top()+c.y+12-a.scroll);a.pointer_down(x,y,false);a.pointer_up(x,y);};
 click(&mut app,neighbor);app.paste("wrapping editor retained");let editor=|a:&App|{let c=&a.forms.controls[&neighbor];(c.value.text(),c.value.cursor,c.value.anchor,c.value.offset,c.dirty_value,c.owner)};let kept=editor(&app);click(&mut app,button);assert_eq!(app.document.title,"Wrapping changed","{}",app.scripting.as_ref().unwrap().report());
 let scene=|a:&mut App|{let glyphs=points(a);assert_eq!(glyphs.len(),14);let width=a.page.border_rects[label].unwrap().width;let columns=width/12;let canvas=a.draw();let rows=[14,17,17,31,17,17,17];
 for(k,(c,gx,gy,scale))in glyphs.iter().copied().enumerate(){assert_eq!(c,if k==5{'\u{bd}'}else{'A'});let rows=if c=='\u{bd}'{[8,25,10,4,11,18,7]}else{rows};assert!(columns>=12);let(expected_x,expected_y)=if k<2{(80+k as i32*12,0)}else{(80+(k as i32-2)*12,24)};assert_eq!((gx,gy-glyphs[0].2),(expected_x,expected_y),"default Latin1 AI symbol word boundary before fragmented word");assert_eq!(scale,2);assert!(gx+12<=80+width);
 for y in 0..7{for x in 0..5{let pixel=canvas.pixels[(a.content_top()+gy+y*scale-a.scroll)as usize*canvas.width+(gx+x*scale)as usize]&0xffffff;assert_eq!(pixel,if rows[y as usize]&(1<<(4-x))!=0{0xa02030}else{0xffffff},"wrapped glyph{k}/{x}/{y}");}}
 }
 };
 scene(&mut app);let after_pixels=app.draw().pixels.iter().filter(|&&c|c&0xffffff==0xa02030).count();assert_eq!(after_pixels,13*72+60);println!("latin1-ambiguous-collapsed-boundary App: after_visible_label_pixels={after_pixels} glyphs=14");
 for(width,height)in[(600,440),(640,360)]{app.resize(width,height+chrome);app.set_scroll(30);assert_eq!(app.scroll,30);scene(&mut app);assert_eq!(editor(&app),kept);let r=app.page.runs.iter().find(|r|app.document.nodes[link].children.contains(&r.node)&&!r.text.is_empty()).unwrap();let(x,y)=(r.x+1,app.content_top()+r.y+1-app.scroll);assert_eq!(app.page.link_node_at(r.x+1,r.y+1),Some(link));let(action,hit)=app.primary_anchor_down(x,y,false);assert!(matches!(action,PlatformAction::None));let hit=hit.unwrap();assert!(app.anchor_hit_valid(&hit,x,y,false,0));app.pointer_cancel();let mouse=crate::scripting::AnchorMouseInput{screen_x:x as f64,screen_y:y as f64,..Default::default()};assert!(matches!(app.activate_anchor(hit,x,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));}
 assert_eq!(app.document.title,"Wrapping link 2");assert_eq!(editor(&app),kept);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}

#[test]
fn latin1_ambiguous_boundary_actual_app_preserved_word_priority_pixels_input_links_scroll_resize_and_measurement(){
 struct Fixture(PathBuf);impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
 let fixture=Fixture(std::env::temp_dir().join(format!("chezcat-latin1-ambiguous-preserved-boundary-{}.html",std::process::id())));
 std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Wrapping ready</title><style>
 html,body{margin:0;padding:0;background:white;font-size:16px}
 #run{position:absolute;left:20px;top:20px;width:180px;height:32px}#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
 #label{position:absolute;left:80px;top:110px;width:25vw;line-height:24px;color:#a02030;overflow:hidden;overflow-wrap:normal;white-space:pre-wrap}
 #link{position:absolute;left:440px;top:110px}
 </style></head><body><button id=run type=button>Wrap label</button><form><input id=neighbor name=neighbor value=seed></form><div id=label>AA AAA×AA<span>AAAAAA</span></div><a id=link href=#destination>ZZZ</a><div id=destination style="height:2000px"></div><script>
 var links=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted wrapping link';e.preventDefault();links++;document.title='Wrapping link '+links;};
 document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'trusted wrapping control';var d=document.getElementById('label'),s=d.style,c=getComputedStyle(d);if(!('whiteSpace' in s)||!('whiteSpace' in c)){document.title='Wrapping missing';return;}s.whiteSpace='break-spaces';if(s.whiteSpace!=='break-spaces'||c.whiteSpace!=='break-spaces'||c.getPropertyValue('white-space')!=='break-spaces')throw 'native alias wrapping';document.title='Wrapping changed';};
 </script></body></html>"#).unwrap();
 let mut app=App::new();let chrome=app.height-app.viewport_height();app.resize(640,360+chrome);app.set_javascript_enabled(true);app.open(&fixture.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
 let id=|a:&App,name:&str|(0..a.document.nodes.len()).find(|&n|a.document.attr(n,"id")==Some(name)).unwrap();let label=id(&app,"label");let link=id(&app,"link");let neighbor=id(&app,"neighbor");let button=id(&app,"run");
 let signature=|a:&App|format!("{:?}|{:?}",a.page.border_rects,a.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
 for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}times.sort_unstable();println!("latin1-ambiguous-preserved-boundary App: median_us_per_3_reflows={} batches={times:?}",times[3]);
 let points=|a:&App|a.page.runs.iter().filter(|r|a.document.nodes[label].children.iter().any(|&n|n==r.node||a.document.nodes[n].children.contains(&r.node))).flat_map(|r|r.text.chars().enumerate().filter(|(_,c)|c.is_ascii_alphanumeric()||*c=='\u{d7}').map(move|(i,c)|(c,r.x+r.character_x(i),r.y,r.scale))).collect::<Vec<_>>();
 let before=points(&app);assert_eq!(before.len(),14);println!("latin1-ambiguous-preserved-boundary App: initial_first={:?} initial_last={:?}",before[0],before[13]);
 let before_pixels=app.draw().pixels.iter().filter(|&&c|c&0xffffff==0xa02030).count();println!("latin1-ambiguous-preserved-boundary App: before_visible_label_pixels={before_pixels}");
 let click=|a:&mut App,n:usize|{let c=a.page.controls.iter().find(|c|c.node==n).unwrap();let(x,y)=(c.x+12,a.content_top()+c.y+12-a.scroll);a.pointer_down(x,y,false);a.pointer_up(x,y);};
 click(&mut app,neighbor);app.paste("wrapping editor retained");let editor=|a:&App|{let c=&a.forms.controls[&neighbor];(c.value.text(),c.value.cursor,c.value.anchor,c.value.offset,c.dirty_value,c.owner)};let kept=editor(&app);click(&mut app,button);assert_eq!(app.document.title,"Wrapping changed","{}",app.scripting.as_ref().unwrap().report());
 let scene=|a:&mut App|{let glyphs=points(a);assert_eq!(glyphs.len(),14);let width=a.page.border_rects[label].unwrap().width;let columns=width/12;let canvas=a.draw();let rows=[14,17,17,31,17,17,17];
 for(k,(c,gx,gy,scale))in glyphs.iter().copied().enumerate(){assert_eq!(c,if k==5{'\u{d7}'}else{'A'});let rows=if c=='\u{d7}'{[0,17,10,4,10,17,0]}else{rows};assert!(columns>=12);let(expected_x,expected_y)=if k<2{(80+k as i32*12,0)}else{(80+(k as i32-2)*12,24)};assert_eq!((gx,gy-glyphs[0].2),(expected_x,expected_y),"default Latin1 AI symbol word boundary before fragmented word");assert_eq!(scale,2);assert!(gx+12<=80+width);
 for y in 0..7{for x in 0..5{let pixel=canvas.pixels[(a.content_top()+gy+y*scale-a.scroll)as usize*canvas.width+(gx+x*scale)as usize]&0xffffff;assert_eq!(pixel,if rows[y as usize]&(1<<(4-x))!=0{0xa02030}else{0xffffff},"wrapped glyph{k}/{x}/{y}");}}
 }
 };
 scene(&mut app);let after_pixels=app.draw().pixels.iter().filter(|&&c|c&0xffffff==0xa02030).count();assert_eq!(after_pixels,13*72+36);println!("latin1-ambiguous-preserved-boundary App: after_visible_label_pixels={after_pixels} glyphs=14");
 for(width,height)in[(600,440),(640,360)]{app.resize(width,height+chrome);app.set_scroll(30);assert_eq!(app.scroll,30);scene(&mut app);assert_eq!(editor(&app),kept);let r=app.page.runs.iter().find(|r|app.document.nodes[link].children.contains(&r.node)&&!r.text.is_empty()).unwrap();let(x,y)=(r.x+1,app.content_top()+r.y+1-app.scroll);assert_eq!(app.page.link_node_at(r.x+1,r.y+1),Some(link));let(action,hit)=app.primary_anchor_down(x,y,false);assert!(matches!(action,PlatformAction::None));let hit=hit.unwrap();assert!(app.anchor_hit_valid(&hit,x,y,false,0));app.pointer_cancel();let mouse=crate::scripting::AnchorMouseInput{screen_x:x as f64,screen_y:y as f64,..Default::default()};assert!(matches!(app.activate_anchor(hit,x,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));}
 assert_eq!(app.document.title,"Wrapping link 2");assert_eq!(editor(&app),kept);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}

#[test]
fn curly_quote_boundary_actual_app_collapsed_word_priority_pixels_input_links_scroll_resize_and_measurement(){
 struct Fixture(PathBuf);impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
 let fixture=Fixture(std::env::temp_dir().join(format!("chezcat-curly-quote-collapsed-boundary-{}.html",std::process::id())));
 std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Wrapping ready</title><style>
 html,body{margin:0;padding:0;background:white;font-size:16px}
 #run{position:absolute;left:20px;top:20px;width:180px;height:32px}#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
 #label{position:absolute;left:80px;top:110px;width:25vw;line-height:24px;color:#a02030;overflow:hidden;overflow-wrap:normal;white-space:normal}
 #link{position:absolute;left:440px;top:110px}
 </style></head><body><button id=run type=button>Wrap label</button><form><input id=neighbor name=neighbor value=seed></form><div id=label>AA Don’<span>tReplace</span></div><a id=link href=#destination>ZZZ</a><div id=destination style="height:2000px"></div><script>
 var links=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted wrapping link';e.preventDefault();links++;document.title='Wrapping link '+links;};
 document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'trusted wrapping control';var d=document.getElementById('label'),s=d.style,c=getComputedStyle(d);if(!('whiteSpace' in s)||!('whiteSpace' in c)){document.title='Wrapping missing';return;}s.whiteSpace='pre-line';if(s.whiteSpace!=='pre-line'||c.whiteSpace!=='pre-line'||c.getPropertyValue('white-space')!=='pre-line')throw 'native alias wrapping';document.title='Wrapping changed';};
 </script></body></html>"#).unwrap();
 let mut app=App::new();let chrome=app.height-app.viewport_height();app.resize(640,360+chrome);app.set_javascript_enabled(true);app.open(&fixture.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
 let id=|a:&App,name:&str|(0..a.document.nodes.len()).find(|&n|a.document.attr(n,"id")==Some(name)).unwrap();let label=id(&app,"label");let link=id(&app,"link");let neighbor=id(&app,"neighbor");let button=id(&app,"run");
 let signature=|a:&App|format!("{:?}|{:?}",a.page.border_rects,a.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
 for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}times.sort_unstable();println!("curly-quote-collapsed-boundary App: median_us_per_3_reflows={} batches={times:?}",times[3]);
 let points=|a:&App|a.page.runs.iter().filter(|r|a.document.nodes[label].children.iter().any(|&n|n==r.node||a.document.nodes[n].children.contains(&r.node))).flat_map(|r|r.text.chars().enumerate().filter(|(_,c)|!c.is_ascii_whitespace()).map(move|(i,c)|(c,r.x+r.character_x(i),r.y,r.scale))).collect::<Vec<_>>();
 let before=points(&app);assert_eq!(before.len(),14);println!("curly-quote-collapsed-boundary App: initial_first={:?} initial_last={:?}",before[0],before[13]);
 let before_pixels=app.draw().pixels.iter().filter(|&&c|c&0xffffff==0xa02030).count();println!("curly-quote-collapsed-boundary App: before_visible_label_pixels={before_pixels}");
 let click=|a:&mut App,n:usize|{let c=a.page.controls.iter().find(|c|c.node==n).unwrap();let(x,y)=(c.x+12,a.content_top()+c.y+12-a.scroll);a.pointer_down(x,y,false);a.pointer_up(x,y);};
 click(&mut app,neighbor);app.paste("wrapping editor retained");let editor=|a:&App|{let c=&a.forms.controls[&neighbor];(c.value.text(),c.value.cursor,c.value.anchor,c.value.offset,c.dirty_value,c.owner)};let kept=editor(&app);click(&mut app,button);assert_eq!(app.document.title,"Wrapping changed","{}",app.scripting.as_ref().unwrap().report());
 let scene=|a:&mut App|{let glyphs=points(a);assert_eq!(glyphs.len(),14);let width=a.page.border_rects[label].unwrap().width;let columns=width/12;let canvas=a.draw();
 for(k,(c,gx,gy,scale))in glyphs.iter().copied().enumerate(){assert_eq!(c,"AADon’tReplace".chars().nth(k).unwrap());let rows=match c{'A'=>[14,17,17,31,17,17,17],'D'=>[28,18,17,17,17,18,28],'o'=>[0,0,14,17,17,17,14],'n'=>[0,0,22,25,17,17,17],'’'=>[4,4,8,0,0,0,0],'t'=>[8,8,30,8,8,9,6],'R'=>[30,17,17,30,20,18,17],'e'=>[0,0,14,17,31,16,14],'p'=>[0,0,30,17,30,16,16],'l'=>[12,4,4,4,4,4,14],'a'=>[0,0,14,1,15,17,15],'c'=>[0,0,15,16,16,16,15],'T'=>[31,4,4,4,4,4,4],'“'=>[5,10,10,0,0,0,0],'d'=>[1,1,13,19,17,17,15],'”'=>[10,10,20,0,0,0,0],'N'=>[17,25,25,21,19,19,17],'w'=>[0,0,17,17,21,21,10],_=>panic!("unexpected original label glyph")};assert!(columns>=12);let(expected_x,expected_y)=if k<2{(80+k as i32*12,0)}else{(80+(k as i32-2)*12,24)};assert_eq!((gx,gy-glyphs[0].2),(expected_x,expected_y),"default curly quotation word boundary before fragmented word");assert_eq!(scale,2);assert!(gx+12<=80+width);
 for y in 0..7{for x in 0..5{let pixel=canvas.pixels[(a.content_top()+gy+y*scale-a.scroll)as usize*canvas.width+(gx+x*scale)as usize]&0xffffff;assert_eq!(pixel,if rows[y as usize]&(1<<(4-x))!=0{0xa02030}else{0xffffff},"wrapped glyph{k}/{x}/{y}");}}
 }
 };
 scene(&mut app);let after_pixels=app.draw().pixels.iter().filter(|&&c|c&0xffffff==0xa02030).count();assert_eq!(after_pixels,736);println!("curly-quote-collapsed-boundary App: after_visible_label_pixels={after_pixels} glyphs=14");
 for(width,height)in[(600,440),(640,360)]{app.resize(width,height+chrome);app.set_scroll(30);assert_eq!(app.scroll,30);scene(&mut app);assert_eq!(editor(&app),kept);let r=app.page.runs.iter().find(|r|app.document.nodes[link].children.contains(&r.node)&&!r.text.is_empty()).unwrap();let(x,y)=(r.x+1,app.content_top()+r.y+1-app.scroll);assert_eq!(app.page.link_node_at(r.x+1,r.y+1),Some(link));let(action,hit)=app.primary_anchor_down(x,y,false);assert!(matches!(action,PlatformAction::None));let hit=hit.unwrap();assert!(app.anchor_hit_valid(&hit,x,y,false,0));app.pointer_cancel();let mouse=crate::scripting::AnchorMouseInput{screen_x:x as f64,screen_y:y as f64,..Default::default()};assert!(matches!(app.activate_anchor(hit,x,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));}
 assert_eq!(app.document.title,"Wrapping link 2");assert_eq!(editor(&app),kept);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}

#[test]
fn curly_quote_boundary_actual_app_preserved_word_priority_pixels_input_links_scroll_resize_and_measurement(){
 struct Fixture(PathBuf);impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
 let fixture=Fixture(std::env::temp_dir().join(format!("chezcat-curly-quote-preserved-boundary-{}.html",std::process::id())));
 std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Wrapping ready</title><style>
 html,body{margin:0;padding:0;background:white;font-size:16px}
 #run{position:absolute;left:20px;top:20px;width:180px;height:32px}#neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
 #label{position:absolute;left:80px;top:110px;width:25vw;line-height:24px;color:#a02030;overflow:hidden;overflow-wrap:normal;white-space:pre-wrap}
 #link{position:absolute;left:440px;top:110px}
 </style></head><body><button id=run type=button>Wrap label</button><form><input id=neighbor name=neighbor value=seed></form><div id=label>AA Tap“Read<span>”Now</span></div><a id=link href=#destination>ZZZ</a><div id=destination style="height:2000px"></div><script>
 var links=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted wrapping link';e.preventDefault();links++;document.title='Wrapping link '+links;};
 document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'trusted wrapping control';var d=document.getElementById('label'),s=d.style,c=getComputedStyle(d);if(!('whiteSpace' in s)||!('whiteSpace' in c)){document.title='Wrapping missing';return;}s.whiteSpace='break-spaces';if(s.whiteSpace!=='break-spaces'||c.whiteSpace!=='break-spaces'||c.getPropertyValue('white-space')!=='break-spaces')throw 'native alias wrapping';document.title='Wrapping changed';};
 </script></body></html>"#).unwrap();
 let mut app=App::new();let chrome=app.height-app.viewport_height();app.resize(640,360+chrome);app.set_javascript_enabled(true);app.open(&fixture.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
 let id=|a:&App,name:&str|(0..a.document.nodes.len()).find(|&n|a.document.attr(n,"id")==Some(name)).unwrap();let label=id(&app,"label");let link=id(&app,"link");let neighbor=id(&app,"neighbor");let button=id(&app,"run");
 let signature=|a:&App|format!("{:?}|{:?}",a.page.border_rects,a.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
 for _ in 0..7{let start=std::time::Instant::now();for _ in 0..3{app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}times.sort_unstable();println!("curly-quote-preserved-boundary App: median_us_per_3_reflows={} batches={times:?}",times[3]);
 let points=|a:&App|a.page.runs.iter().filter(|r|a.document.nodes[label].children.iter().any(|&n|n==r.node||a.document.nodes[n].children.contains(&r.node))).flat_map(|r|r.text.chars().enumerate().filter(|(_,c)|!c.is_ascii_whitespace()).map(move|(i,c)|(c,r.x+r.character_x(i),r.y,r.scale))).collect::<Vec<_>>();
 let before=points(&app);assert_eq!(before.len(),14);println!("curly-quote-preserved-boundary App: initial_first={:?} initial_last={:?}",before[0],before[13]);
 let before_pixels=app.draw().pixels.iter().filter(|&&c|c&0xffffff==0xa02030).count();println!("curly-quote-preserved-boundary App: before_visible_label_pixels={before_pixels}");
 let click=|a:&mut App,n:usize|{let c=a.page.controls.iter().find(|c|c.node==n).unwrap();let(x,y)=(c.x+12,a.content_top()+c.y+12-a.scroll);a.pointer_down(x,y,false);a.pointer_up(x,y);};
 click(&mut app,neighbor);app.paste("wrapping editor retained");let editor=|a:&App|{let c=&a.forms.controls[&neighbor];(c.value.text(),c.value.cursor,c.value.anchor,c.value.offset,c.dirty_value,c.owner)};let kept=editor(&app);click(&mut app,button);assert_eq!(app.document.title,"Wrapping changed","{}",app.scripting.as_ref().unwrap().report());
 let scene=|a:&mut App|{let glyphs=points(a);assert_eq!(glyphs.len(),14);let width=a.page.border_rects[label].unwrap().width;let columns=width/12;let canvas=a.draw();
 for(k,(c,gx,gy,scale))in glyphs.iter().copied().enumerate(){assert_eq!(c,"AATap“Read”Now".chars().nth(k).unwrap());let rows=match c{'A'=>[14,17,17,31,17,17,17],'D'=>[28,18,17,17,17,18,28],'o'=>[0,0,14,17,17,17,14],'n'=>[0,0,22,25,17,17,17],'’'=>[4,4,8,0,0,0,0],'t'=>[8,8,30,8,8,9,6],'R'=>[30,17,17,30,20,18,17],'e'=>[0,0,14,17,31,16,14],'p'=>[0,0,30,17,30,16,16],'l'=>[12,4,4,4,4,4,14],'a'=>[0,0,14,1,15,17,15],'c'=>[0,0,15,16,16,16,15],'T'=>[31,4,4,4,4,4,4],'“'=>[5,10,10,0,0,0,0],'d'=>[1,1,13,19,17,17,15],'”'=>[10,10,20,0,0,0,0],'N'=>[17,25,25,21,19,19,17],'w'=>[0,0,17,17,21,21,10],_=>panic!("unexpected original label glyph")};assert!(columns>=12);let(expected_x,expected_y)=if k<2{(80+k as i32*12,0)}else{(80+(k as i32-2)*12,24)};assert_eq!((gx,gy-glyphs[0].2),(expected_x,expected_y),"default curly quotation word boundary before fragmented word");assert_eq!(scale,2);assert!(gx+12<=80+width);
 for y in 0..7{for x in 0..5{let pixel=canvas.pixels[(a.content_top()+gy+y*scale-a.scroll)as usize*canvas.width+(gx+x*scale)as usize]&0xffffff;assert_eq!(pixel,if rows[y as usize]&(1<<(4-x))!=0{0xa02030}else{0xffffff},"wrapped glyph{k}/{x}/{y}");}}
 }
 };
 scene(&mut app);let after_pixels=app.draw().pixels.iter().filter(|&&c|c&0xffffff==0xa02030).count();assert_eq!(after_pixels,760);println!("curly-quote-preserved-boundary App: after_visible_label_pixels={after_pixels} glyphs=14");
 for(width,height)in[(600,440),(640,360)]{app.resize(width,height+chrome);app.set_scroll(30);assert_eq!(app.scroll,30);scene(&mut app);assert_eq!(editor(&app),kept);let r=app.page.runs.iter().find(|r|app.document.nodes[link].children.contains(&r.node)&&!r.text.is_empty()).unwrap();let(x,y)=(r.x+1,app.content_top()+r.y+1-app.scroll);assert_eq!(app.page.link_node_at(r.x+1,r.y+1),Some(link));let(action,hit)=app.primary_anchor_down(x,y,false);assert!(matches!(action,PlatformAction::None));let hit=hit.unwrap();assert!(app.anchor_hit_valid(&hit,x,y,false,0));app.pointer_cancel();let mouse=crate::scripting::AnchorMouseInput{screen_x:x as f64,screen_y:y as f64,..Default::default()};assert!(matches!(app.activate_anchor(hit,x,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));}
 assert_eq!(app.document.title,"Wrapping link 2");assert_eq!(editor(&app),kept);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}
fn latin_tracking_actual_app_scene(preserved: bool) {
    struct Fixture(PathBuf);
    impl Drop for Fixture { fn drop(&mut self) { let _ = std::fs::remove_file(&self.0); } }
    let fixture = Fixture(std::env::temp_dir().join(format!("chezcat-latin-tracking-{}-{preserved}.html", std::process::id())));
    let (label_text, mode, width, expected) = if preserved {
        ("AA “Dé<span>jà”</span>", "pre-wrap", "18.6vw", "AA“Déjà”")
    } else { ("AA Caf<span>é</span>", "normal", "14.8vw", "AACafé") };
    let html = r#"<!doctype html><html><head><title>Tracking ready</title><style>
    html,body{margin:0;padding:0;background:white;font-size:16px}
    #run{position:absolute;left:20px;top:20px;width:180px;height:32px}
    #neighbor{position:absolute;left:240px;top:20px;width:180px;height:32px}
    #label{position:absolute;left:80px;top:110px;width:WIDTH;line-height:24px;color:#a02030;overflow:hidden;overflow-wrap:normal;white-space:MODE;letter-spacing:0px}
    #link{position:absolute;left:440px;top:110px}
    </style></head><body><button id=run type=button>Space label</button><form><input id=neighbor name=neighbor value=seed></form><div id=label>LABEL</div><a id=link href=#destination>ZZZ</a><div id=destination style="height:2000px"></div><script>
    var links=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted tracking link';e.preventDefault();links++;document.title='Tracking link '+links;};
    document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'trusted tracking control';var d=document.getElementById('label'),s=d.style,c=getComputedStyle(d);if(c.letterSpacing!=='normal')throw 'initial tracking';s.letterSpacing='2px';if(s.letterSpacing!=='2px'||c.letterSpacing!=='2px'||c.getPropertyValue('letter-spacing')!=='2px')throw 'native tracking alias';document.title='Tracking changed';};
    </script></body></html>"#.replace("WIDTH", width).replace("MODE", mode).replace("LABEL", label_text);
    std::fs::write(&fixture.0, html).unwrap();
    let mut app = App::new(); let chrome = app.height - app.viewport_height();
    app.resize(640, 360 + chrome); app.set_javascript_enabled(true); app.open(&fixture.0);
    assert!(!app.failed && !app.is_loading(), "{}", app.status);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", app.scripting.as_ref().unwrap().report());
    let id = |a: &App, name: &str| (0..a.document.nodes.len()).find(|&n| a.document.attr(n, "id") == Some(name)).unwrap();
    let (label, neighbor, button, link) = (id(&app, "label"), id(&app, "neighbor"), id(&app, "run"), id(&app, "link"));
    let points = |a: &App| a.page.runs.iter().filter(|r| a.document.nodes[label].children.iter().any(|&n| n == r.node || a.document.nodes[n].children.contains(&r.node)))
        .flat_map(|r| r.text.chars().enumerate().filter(|(_, c)| !c.is_ascii_whitespace())
            .map(move |(i, c)| (c, r.x + r.character_x(i), r.y, r.scale))).collect::<Vec<_>>();
    let before = points(&app); assert_eq!(before.iter().map(|g| g.0).collect::<String>(), expected);
    assert!(before.iter().all(|g| g.2 == before[0].2));
    let ink = |a: &mut App| a.draw().pixels.iter().filter(|&&p| p & 0xffffff == 0xa02030).count();
    let before_ink = ink(&mut app);
    println!("latin tracking App {mode}: initial={before:?} before_visible_label_pixels={before_ink}");
    let click = |a: &mut App, node: usize| {
        let r = a.page.controls.iter().find(|r| r.node == node).unwrap();
        let (x, y) = (r.x + 12, a.content_top() + r.y + 12 - a.scroll);
        a.pointer_down(x, y, false); a.pointer_up(x, y);
    };
    click(&mut app, neighbor); app.paste("tracking editor retained");
    let editor = |a: &App| { let c = &a.forms.controls[&neighbor];
        (c.value.text(), c.value.cursor, c.value.anchor, c.value.offset, c.dirty_value, c.owner) };
    let kept = editor(&app); click(&mut app, button);
    assert_eq!(app.document.title, "Tracking changed", "{}", app.scripting.as_ref().unwrap().report());
    let signature = |a: &App| format!("{:?}|{:?}", a.page.border_rects, a.page.items);
    let original = signature(&app); let pixels = app.draw().pixels; let mut times = Vec::new();
    for _ in 0..7 {
        let start = std::time::Instant::now(); for _ in 0..3 { app.reflow(); }
        times.push(start.elapsed().as_micros()); assert_eq!(signature(&app), original); assert_eq!(app.draw().pixels, pixels);
    }
    times.sort_unstable();
    println!("latin tracking App {mode}: median_us_per_3_reflows={} batches={times:?} observed={:?}", times[3], points(&app));
    let scene = |a: &mut App| {
        let glyphs = points(a); assert_eq!(glyphs.iter().map(|g| g.0).collect::<String>(), expected);
        let canvas = a.draw();
        for (i, (c, x, y, scale)) in glyphs.iter().copied().enumerate() {
            let (column, row) = if i < 2 { (i, 0) } else { (i - 2, 24) };
            assert_eq!((x, y - glyphs[0].2), (80 + 14 * column as i32, row), "{mode}/{c}/{i}");
            assert_eq!(scale, 2);
            let rows = match c {
                'A' => [14,17,17,31,17,17,17], 'C' => [15,16,16,16,16,16,15],
                'a' => [0,0,14,1,15,17,15], 'f' => [6,9,8,30,8,8,8],
                'é' => [2,4,14,17,31,16,14], 'D' => [28,18,17,17,17,18,28],
                'j' => [2,0,6,2,2,18,12], 'à' => [8,4,14,1,15,17,15],
                '“' => [5,10,10,0,0,0,0], '”' => [10,10,20,0,0,0,0],
                _ => panic!("unexpected tracking label glyph"),
            };
            for row in 0..7 { for column in 0..5 {
                let pixel = canvas.pixels[(a.content_top() + y + row * scale - a.scroll) as usize * canvas.width + (x + column * scale) as usize] & 0xffffff;
                assert_eq!(pixel, if rows[row as usize] & (1 << (4 - column)) != 0 { 0xa02030 } else { 0xffffff }, "{mode}/{i}/{row}/{column}");
            }}
        }
    };
    scene(&mut app); let after_ink = ink(&mut app);
    assert_eq!(after_ink, if preserved { 420 } else { 364 });
    assert_eq!(before_ink, after_ink, "tracking changes placement, preserving glyph coverage");
    println!("latin tracking App {mode}: after_visible_label_pixels={after_ink}");
    for (width, height) in [(600, 440), (640, 360)] {
        app.resize(width, height + chrome); app.set_scroll(30); assert_eq!(app.scroll, 30);
        scene(&mut app); assert_eq!(editor(&app), kept);
        let r = app.page.runs.iter().find(|r| app.document.nodes[link].children.contains(&r.node) && !r.text.is_empty()).unwrap();
        let (x, y) = (r.x + 1, app.content_top() + r.y + 1 - app.scroll);
        assert_eq!(app.page.link_node_at(r.x + 1, r.y + 1), Some(link));
        let (action, hit) = app.primary_anchor_down(x, y, false); assert!(matches!(action, PlatformAction::None));
        let hit = hit.unwrap(); assert!(app.anchor_hit_valid(&hit, x, y, false, 0)); app.pointer_cancel();
        let mouse = crate::scripting::AnchorMouseInput { screen_x: x as f64, screen_y: y as f64, ..Default::default() };
        assert!(matches!(app.activate_anchor(hit, x, y, false, mouse).unwrap(), super::anchor::AnchorDefault::Cancelled));
    }
    assert_eq!(app.document.title, "Tracking link 2"); assert_eq!(editor(&app), kept);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", app.scripting.as_ref().unwrap().report());
}

#[test]
fn latin_tracking_actual_app_collapsed_label_pixels_input_links_scroll_resize_and_measurement() {
    latin_tracking_actual_app_scene(false);
}

#[test]
fn latin_tracking_actual_app_preserved_label_pixels_input_links_scroll_resize_and_measurement() {
    latin_tracking_actual_app_scene(true);
}

// Both scenes retain bitmap geometry checks alongside native input and link actions.
