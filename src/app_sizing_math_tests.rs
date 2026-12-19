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
