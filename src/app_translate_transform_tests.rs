//! Original App translation proof through real CSSOM, paint and trusted input.
use super::*;
use super::anchor::AnchorDefault;
use crate::scripting::AnchorMouseInput;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "chezcat-translate-app-{}-{}.html", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::write(&path, r#"<!doctype html><html><head><title>Translate pending</title><style>
html,body,form{margin:0;padding:0;border:0;background:#ffffff}
#neighbor{display:block;position:fixed;left:20px;top:20px;width:180px;height:32px;margin:0}
#change{display:block;position:fixed;left:220px;top:20px;width:160px;height:32px;margin:0;padding:0}
#flow{display:block;width:100px;height:24px;margin:100px 0 0 20px;padding:0;border:0;background:#228844}
#menu{position:absolute;left:220px;top:160px;width:180px;height:80px;margin:0;padding:0;border:0;background:#336699}
#subject{display:block;position:absolute;left:10px;top:10px;width:60px;height:20px;margin:0;padding:0;border:0;background:#cc3300}
#choice{display:block;position:absolute;left:90px;top:10px;width:80px;height:28px;margin:0;padding:0}
#menu.sheet{transform:translate(30px, 20px)}
#menu.sheet #subject{transform:translate(7px, 3px)}
</style></head><body><div id=flow></div><form id=f><input id=neighbor name=neighbor value="neighbor seed"><button id=change name=change type=button>Translate menu</button><div id=menu><a id=subject href=#destination></a><button id=choice name=choice type=button>Choose</button></div></form><div id=destination></div><script>
var menu=document.getElementById('menu'),subject=document.getElementById('subject'),changes=0,links=0,choices=0;
function measured(x,y,lx,ly){
 // The margin of #flow goes through the body, so the body begins at 100.
 if(menu.offsetLeft!==220||menu.offsetTop!==60||subject.offsetLeft!==10||subject.offsetTop!==10||subject.offsetParent!==menu)throw 'translation changed layout offsets';
 var m=menu.getBoundingClientRect(),s=subject.getBoundingClientRect(),flow=document.getElementById('flow').getBoundingClientRect();
 if(m.x!==x||m.y!==y||m.width!==180||m.height!==80||s.x!==lx||s.y!==ly||s.width!==60||s.height!==20)throw 'translation missing from actual DOMRect';
 if(flow.x!==20||flow.y!==100||flow.width!==100||flow.height!==24)throw 'translation moved normal flow';
 if(subject.parentNode!==menu||document.getElementById('choice').form!==document.getElementById('f'))throw 'translation changed native ownership';
}
document.getElementById('change').onclick=function(event){
 if(!event.isTrusted||event.currentTarget!==this||this.form!==document.getElementById('f'))throw 'trusted owned button required';
 if(changes===0){
  var before=menu.getBoundingClientRect();if(before.x!==220||before.y!==160)throw 'initial rendered menu';
  Object.assign(menu.style,{transform:'translate(100px, 40px)'});
  measured(320,200,330,210);document.title='Translated';
 }else if(changes===1){
  if(menu.style.removeProperty('transform')!=='translate(100px, 40px)')throw 'clear must remove the authored transform';
  measured(220,160,230,170);document.title='Cleared';
 }else if(changes===2){
  menu.className='sheet';measured(250,180,267,193);document.title='Sheet';
 }else if(changes===3){
  menu.className='';measured(220,160,230,170);document.title='Restored';
 }else throw 'unexpected activation';
 changes++;
};
subject.addEventListener('click',function(event){
 if(!event.isTrusted||event.currentTarget!==this||this!==subject)throw 'trusted moved link required';
 event.preventDefault();links++;document.title='Link'+links;
});
document.getElementById('choice').onclick=function(event){
 if(!event.isTrusted||event.currentTarget!==this||this.form!==document.getElementById('f'))throw 'trusted moved native choice required';
 choices++;document.title='Choice'+choices;
};
document.title='Translate_ready';
</script></body></html>"#).unwrap();
        Self(path)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) { let _ = std::fs::remove_file(&self.0); }
}
fn id(app: &App, name: &str) -> usize {
    (0..app.document.nodes.len()).find(|&node| app.document.attr(node, "id") == Some(name)).unwrap()
}
fn clean(app: &App) {
    assert!(!app.failed && !app.is_loading(), "{}", app.status);
    let page = app.scripting.as_ref().unwrap();
    assert_eq!(page.error_count(), 0, "{}", page.report());
    assert!(!page.has_navigation_request());
}
fn click_control(app: &mut App, name: &str) {
    let node = id(app, name);
    let r = app.page.controls.iter().find(|r| r.node == node).unwrap();
    let (x, page_y) = (r.x + r.width / 2, r.y + r.height / 2);
    assert_eq!(app.page.control_at(x, page_y), Some(node));
    let y = app.content_top() + page_y - app.scroll;
    assert!(matches!(app.pointer_down(x, y, false), PlatformAction::None));
    assert!(matches!(app.pointer_up(x, y), PlatformAction::None));
    clean(app);
}
fn click_link(app: &mut App, point: (i32, i32)) {
    let (action, hit) = app.primary_anchor_down(point.0, point.1, false);
    assert!(matches!(action, PlatformAction::None));
    let hit = hit.expect("Translated visible link must admit the actual down");
    assert!(app.anchor_hit_valid(&hit, point.0, point.1, false, 0));
    app.pointer_cancel();
    let input = AnchorMouseInput { screen_x: f64::from(point.0), screen_y: f64::from(point.1), ..AnchorMouseInput::default() };
    assert!(matches!(app.activate_anchor(hit, point.0, point.1, false, input).unwrap(), AnchorDefault::Cancelled));
    assert!(matches!(app.drag, Drag::None));
    clean(app);
}
fn editor(app: &App) -> (String, usize, usize, usize, bool, Option<usize>) {
    let c = &app.forms.controls[&id(app, "neighbor")];
    (c.value.text(), c.value.cursor, c.value.anchor, c.value.offset, c.dirty_value, c.owner)
}
fn native_controls(app: &App) {
    assert_eq!(app.forms.controls.len(), 3);
    for (name, kind) in [("neighbor", Kind::Text), ("change", Kind::Button), ("choice", Kind::Button)] {
        let c = &app.forms.controls[&id(app, name)];
        assert_eq!(c.kind, kind);
        assert_eq!(c.name, name);
        assert_eq!(c.owner, Some(id(app, "f")));
    }
    assert_eq!(app.forms.text_default_value(id(app, "neighbor")).unwrap(), "neighbor seed");
    assert_eq!(app.page.control_at(110, 36), Some(id(app, "neighbor")));
}
fn pixel(app: &App, x: i32, page_y: i32) -> u32 {
    let canvas = app.draw();
    let y = app.content_top() + page_y - app.scroll;
    assert!(x >= 0 && y >= 0 && (x as usize) < canvas.width && (y as usize) < canvas.height);
    canvas.pixels[y as usize * canvas.width + x as usize]
}
fn scene(app: &App, menu: (i32, i32), link: (i32, i32)) -> (i32, i32) {
    for (name, raw_origin, visual_origin, width, height) in [
        ("menu", (220, 160), menu, 180, 80),
        ("subject", (230, 170), link, 60, 20),
        ("flow", (20, 100), (20, 100), 100, 24),
        ("choice", (310, 170), (menu.0 + 90, menu.1 + 10), 80, 28),
    ] {
        let node = id(app, name);
        let raw = app.page.border_rects[node].unwrap();
        assert_eq!((raw.x, raw.y), raw_origin, "{name} layout origin");
        assert_eq!((raw.width, raw.height), (width, height), "{name} layout size");
        if app.page.visual_border_rects.is_empty() {
            assert_eq!(raw_origin, visual_origin, "{name} untransformed origin");
        } else {
            assert!(!app.page.visual_unavailable[node], "{name} visual geometry");
            let visual = app.page.visual_border_rects[node].unwrap();
            assert_eq!((visual.x, visual.y), (f64::from(visual_origin.0), f64::from(visual_origin.1)), "{name} visual origin");
            assert_eq!((visual.width, visual.height), (f64::from(width), f64::from(height)), "{name} visual size");
        }
    }
    assert_eq!(pixel(app, 30, 110), 0x228844);
    assert_eq!(pixel(app, menu.0 + 5, menu.1 + 5), 0x336699);
    for (dx, dy) in [(0, 0), (30, 10), (59, 19)] {
        assert_eq!(pixel(app, link.0 + dx, link.1 + dy), 0xcc3300);
        assert_eq!(app.page.link_node_at(link.0 + dx, link.1 + dy), Some(id(app, "subject")));
    }
    assert_eq!(app.page.link_node_at(link.0 + 60, link.1 + 10), None);
    assert_eq!(app.page.control_at(menu.0 + 130, menu.1 + 24), Some(id(app, "choice")));
    let point = (link.0 + 30, app.content_top() + link.1 + 10 - app.scroll);
    assert!(app.anchor_hit(point.0, point.1, 0).is_some());
    point
}

#[test]
fn translate_transform_actual_app_assign_clear_stylesheet_nested_pixels_hits_and_stable_offsets() {
    let fixture = Fixture::new();
    let mut app = App::new();
    app.resize(640, 480);
    app.set_javascript_enabled(true);
    app.open(&fixture.0);
    clean(&app);
    assert_eq!(app.document.title, "Translate_ready");
    let raw = app.raw.clone();
    let location = app.location.clone();
    let history = (app.history_index, app.history.len());
    native_controls(&app);
    let initial = scene(&app, (220, 160), (230, 170));
    click_control(&mut app, "neighbor");
    assert!(matches!(app.key(0x41, true, false, false), PlatformAction::None));
    app.paste("neighbor kept");
    assert!(matches!(app.key(0x24, false, false, false), PlatformAction::None));
    for _ in 0..2 { assert!(matches!(app.key(0x27, false, false, false), PlatformAction::None)); }
    for _ in 0..3 { assert!(matches!(app.key(0x27, false, true, false), PlatformAction::None)); }
    let preserved = editor(&app);
    assert_eq!((preserved.0.as_str(), preserved.1, preserved.2), ("neighbor kept", 5, 2));
    assert!(preserved.4);

    // First new capability write: Object.assign to genuine element.style.
    click_control(&mut app, "change");
    assert_eq!(app.document.title, "Translated");
    let translated = scene(&app, (320, 200), (330, 210));
    assert_eq!(pixel(&app, 260, 180), 0xffffff);
    assert!(app.anchor_hit(initial.0, initial.1, 0).is_none());
    assert_eq!(app.page.control_at(350, 184), None);
    click_link(&mut app, translated);
    assert_eq!(app.document.title, "Link1");
    click_control(&mut app, "choice");
    assert_eq!(app.document.title, "Choice1");
    assert_eq!(editor(&app), preserved);
    native_controls(&app);

    click_control(&mut app, "change");
    assert_eq!(app.document.title, "Cleared");
    assert_eq!(scene(&app, (220, 160), (230, 170)), initial);
    assert_eq!(pixel(&app, 360, 220), 0x336699);
    assert!(app.anchor_hit(translated.0, translated.1, 0).is_none());
    assert_eq!(app.page.control_at(450, 224), None);

    click_control(&mut app, "change");
    assert_eq!(app.document.title, "Sheet");
    let nested = scene(&app, (250, 180), (267, 193));
    assert_eq!(pixel(&app, 260, 180), 0x336699);
    assert!(app.anchor_hit(initial.0, initial.1, 0).is_none());
    click_link(&mut app, nested);
    assert_eq!(app.document.title, "Link2");
    click_control(&mut app, "choice");
    assert_eq!(app.document.title, "Choice2");
    assert_eq!(editor(&app), preserved);

    click_control(&mut app, "change");
    assert_eq!(app.document.title, "Restored");
    assert_eq!(scene(&app, (220, 160), (230, 170)), initial);
    assert_eq!(pixel(&app, 297, 203), 0x336699);
    assert!(app.anchor_hit(nested.0, nested.1, 0).is_none());
    assert_eq!(editor(&app), preserved);
    native_controls(&app);
    assert_eq!(app.raw, raw);
    assert_eq!(app.location, location);
    assert_eq!((app.history_index, app.history.len()), history);
    clean(&app);
}


#[test]
fn translation_lists_actual_app_pixels_scroll_styles_input_and_measurement() {
    let fixture=Fixture::new();
    let source=std::fs::read_to_string(&fixture.0).unwrap();
    let source=source.replace("#menu.sheet{", "#menu{transform:translateX(25%) translateY(50%) translate(55px,0px)}#menu.sheet{")
        .replace("#menu.sheet{transform:translate(30px, 20px)}", "#menu.sheet{transform:translateX(10px) translateY(20px) translateX(20px)}")
        .replace("#menu.sheet #subject{transform:translate(7px, 3px)}", "#menu.sheet #subject{transform:translateX(1px) translate(10%,15%)}")
        .replace("<div id=destination></div>","<div id=destination style='height:2000px'></div>");
    std::fs::write(&fixture.0,source).unwrap();
    let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&fixture.0);clean(&app);
    assert_eq!(app.document.title,"Translate_ready");native_controls(&app);
    let ids=[id(&app,"menu"),id(&app,"subject"),id(&app,"choice")];
    let signature=|app:&App|format!("{:?}|{:?}",app.page.border_rects,app.page.items);
    let before=signature(&app);let frame=app.draw();let mut times=Vec::new();
    for _ in 0..7 {let start=std::time::Instant::now();for _ in 0..3 {app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),before);assert_eq!(app.draw().pixels,frame.pixels);}
    times.sort_unstable();println!("translation lists App: median_us_per_3_reflows={} samples={times:?}",times[3]);
    let m=ids[0];println!("translation lists observed raw={:?} visual={:?} unavailable={:?}",app.page.border_rects[m],app.page.visual_border_rects.get(m),app.page.visual_unavailable.get(m));
    let moved=scene(&app,(320,200),(330,210));click_link(&mut app,moved);assert_eq!(app.document.title,"Link1");click_control(&mut app,"choice");assert_eq!(app.document.title,"Choice1");
    click_control(&mut app,"neighbor");app.paste("neighbor kept");let preserved=editor(&app);
    let outcome=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"menu.style.transform='translateX(20px) translateY(10px) translate(5px, 5px)';if(menu.style.transform!=='translateX(20px) translateY(10px) translate(5px, 5px)'||getComputedStyle(menu).transform!=='matrix(1, 0, 0, 1, 25, 15)')throw 'list CSSOM';");
    assert_eq!(outcome.errors,0,"{}",app.scripting.as_ref().unwrap().report());app.reflow();scene(&app,(245,175),(255,185));
    for(width,height)in[(640,480),(480,600)]{app.resize(width,height);app.set_scroll(30);assert_eq!(app.scroll,30);let hit=scene(&app,(245,175),(255,185));click_link(&mut app,hit);assert_eq!(editor(&app),preserved);}
    let outcome=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"if(menu.style.removeProperty('transform')!=='translateX(20px) translateY(10px) translate(5px, 5px)')throw 'list removal';menu.className='sheet';");assert_eq!(outcome.errors,0);app.reflow();scene(&app,(250,180),(267,193));
    assert_eq!([id(&app,"menu"),id(&app,"subject"),id(&app,"choice")],ids);assert_eq!(editor(&app),preserved);app.set_scroll(0);native_controls(&app);clean(&app);
}


#[test]
fn translation_matrices_actual_app_restore_pixels_input_scroll_and_measurement() {
    let fixture=Fixture::new();let source=std::fs::read_to_string(&fixture.0).unwrap()
        .replace("#menu.sheet{","#menu{transform:translate(100px,40px)}#menu.sheet{")
        .replace("<div id=destination></div>","<div id=destination style='height:2000px'></div>");
    std::fs::write(&fixture.0,source).unwrap();let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&fixture.0);clean(&app);native_controls(&app);
    let before=scene(&app,(320,200),(330,210));let ids=[id(&app,"menu"),id(&app,"subject"),id(&app,"choice")];
    let signature=|app:&App|format!("{:?}|{:?}",app.page.border_rects,app.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
    for _ in 0..7 {let start=std::time::Instant::now();for _ in 0..3{app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}
    times.sort_unstable();println!("translation matrices App: median_us_per_3_reflows={} samples={times:?}",times[3]);
    click_link(&mut app,before);click_control(&mut app,"choice");click_control(&mut app,"neighbor");app.paste("matrix kept");let preserved=editor(&app);
    let result=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"var savedMatrix=getComputedStyle(menu).transform;if(savedMatrix!=='matrix(1, 0, 0, 1, 100, 40)')throw 'actual matrix snapshot';menu.style.transform='none';");assert_eq!(result.errors,0);app.reflow();scene(&app,(220,160),(230,170));
    let result=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"Object.assign(menu.style,{transform:savedMatrix});if(menu.style.transform!==savedMatrix||getComputedStyle(menu).transform!==savedMatrix)throw 'actual matrix restoration';");
    println!("translation matrices restoration errors={} report={}",result.errors,app.scripting.as_ref().unwrap().report());assert_eq!(result.errors,0);app.reflow();scene(&app,(320,200),(330,210));
    for(width,height)in[(640,480),(480,600)]{app.resize(width,height);app.set_scroll(30);assert_eq!(app.scroll,30);let hit=scene(&app,(320,200),(330,210));click_link(&mut app,hit);assert_eq!(editor(&app),preserved);}
    let result=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"menu.style.transform='matrix3d(1,0,0,0,0,1,0,0,0,0,1,0,30,20,0,1) translateX(0px)';");assert_eq!(result.errors,0);app.reflow();scene(&app,(250,180),(260,190));
    assert_eq!([id(&app,"menu"),id(&app,"subject"),id(&app,"choice")],ids);assert_eq!(editor(&app),preserved);app.set_scroll(0);native_controls(&app);clean(&app);
}


#[test]
fn individual_translate_actual_app_pixels_input_scroll_resize_and_measurement() {
    let fixture=Fixture::new();let source=std::fs::read_to_string(&fixture.0).unwrap()
        .replace("#menu.sheet{","#menu{translate:25% 50%;transform:translate(55px,0px)}#menu.sheet{")
        .replace("<div id=destination></div>","<div id=destination style='height:2000px'></div>");
    std::fs::write(&fixture.0,source).unwrap();let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&fixture.0);clean(&app);native_controls(&app);
    let signature=|app:&App|format!("{:?}|{:?}",app.page.border_rects,app.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
    for _ in 0..7 {let start=std::time::Instant::now();for _ in 0..3{app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}
    times.sort_unstable();println!("individual translate App: median_us_per_3_reflows={} samples={times:?}",times[3]);
    let m=id(&app,"menu");println!("individual translate observed raw={:?} visual={:?}",app.page.border_rects[m],app.page.visual_border_rects.get(m));
    let before=scene(&app,(320,200),(330,210));let ids=[m,id(&app,"subject"),id(&app,"choice")];click_link(&mut app,before);click_control(&mut app,"choice");click_control(&mut app,"neighbor");app.paste("individual kept");let preserved=editor(&app);
    let result=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"if(getComputedStyle(menu).translate!=='25% 50%'||getComputedStyle(menu).transform!=='matrix(1, 0, 0, 1, 55, 0)')throw 'independent computed properties';Object.assign(menu.style,{translate:'10px 20px'});");
    assert_eq!(result.errors,0,"{}",app.scripting.as_ref().unwrap().report());app.reflow();scene(&app,(285,180),(295,190));
    for(width,height)in[(640,480),(480,600)]{app.resize(width,height);app.set_scroll(30);assert_eq!(app.scroll,30);let hit=scene(&app,(285,180),(295,190));click_link(&mut app,hit);assert_eq!(editor(&app),preserved);}
    let result=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"menu.style.transform='none';if(getComputedStyle(menu).translate!=='10px 20px')throw 'transform clearing changed translate';");assert_eq!(result.errors,0);app.reflow();scene(&app,(230,180),(240,190));
    assert_eq!([id(&app,"menu"),id(&app,"subject"),id(&app,"choice")],ids);assert_eq!(editor(&app),preserved);app.set_scroll(0);native_controls(&app);clean(&app);
}


#[test]
fn calculated_translate_actual_app_pixels_input_scroll_resize_and_measurement() {
    let fixture=Fixture::new();let source=std::fs::read_to_string(&fixture.0).unwrap()
        .replace("#menu.sheet{","#menu{translate:calc(5% + 10px) calc(5px + 0%);transform:translate(calc(25% + 10px),calc(50% - 5px))}#menu.sheet{")
        .replace("<div id=destination></div>","<div id=destination style='height:2000px'></div>");
    std::fs::write(&fixture.0,source).unwrap();let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&fixture.0);clean(&app);native_controls(&app);
    let signature=|app:&App|format!("{:?}|{:?}",app.page.border_rects,app.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
    for _ in 0..7 {let start=std::time::Instant::now();for _ in 0..3{app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}
    times.sort_unstable();println!("calculated translate App: median_us_per_3_reflows={} samples={times:?}",times[3]);
    let m=id(&app,"menu");println!("calculated translate observed raw={:?} visual={:?}",app.page.border_rects[m],app.page.visual_border_rects.get(m));
    let before=scene(&app,(294,200),(304,210));let ids=[m,id(&app,"subject"),id(&app,"choice")];click_link(&mut app,before);click_control(&mut app,"choice");click_control(&mut app,"neighbor");app.paste("calculated kept");let preserved=editor(&app);
    let result=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"if(getComputedStyle(menu).transform!=='matrix(1, 0, 0, 1, 55, 35)')throw 'calculated own transform';Object.assign(menu.style,{translate:'calc(10px + 0%) calc(20px + 0%)'});");
    assert_eq!(result.errors,0,"{}",app.scripting.as_ref().unwrap().report());app.reflow();scene(&app,(285,215),(295,225));
    for(width,height)in[(640,480),(480,600)]{app.resize(width,height);app.set_scroll(30);assert_eq!(app.scroll,30);let hit=scene(&app,(285,215),(295,225));click_link(&mut app,hit);assert_eq!(editor(&app),preserved);}
    let result=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"menu.style.transform='none';");assert_eq!(result.errors,0);app.reflow();scene(&app,(230,180),(240,190));
    assert_eq!([id(&app,"menu"),id(&app,"subject"),id(&app,"choice")],ids);assert_eq!(editor(&app),preserved);app.set_scroll(0);native_controls(&app);clean(&app);
}


#[test]
fn viewport_translate_actual_app_pixels_input_scroll_resize_and_measurement() {
    let fixture=Fixture::new();let source=std::fs::read_to_string(&fixture.0).unwrap()
        .replace("#menu.sheet{","#menu{translate:5vw 5vh;transform:translate(calc(5vw + 5%),calc(5vh - 4px))}#menu.sheet{")
        .replace("<div id=destination></div>","<div id=destination style='height:2000px'></div>");
    std::fs::write(&fixture.0,source).unwrap();let mut app=App::new();app.resize(640,480);
    let chrome=480-app.viewport_height();app.resize(640,400+chrome);
    app.set_javascript_enabled(true);app.open(&fixture.0);clean(&app);native_controls(&app);
    assert_eq!(app.viewport_height(),400);
    let signature=|app:&App|format!("{:?}|{:?}",app.page.border_rects,app.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
    for _ in 0..7 {let start=std::time::Instant::now();for _ in 0..3{app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}
    times.sort_unstable();println!("viewport translate App: median_us_per_3_reflows={} samples={times:?}",times[3]);
    let m=id(&app,"menu");println!("viewport translate observed raw={:?} visual={:?}",app.page.border_rects[m],app.page.visual_border_rects.get(m));
    let before=scene(&app,(293,196),(303,206));let ids=[m,id(&app,"subject"),id(&app,"choice")];
    click_link(&mut app,before);click_control(&mut app,"choice");click_control(&mut app,"neighbor");app.paste("viewport kept");let preserved=editor(&app);
    for(width,height,x,y)in[(640,400,293,196),(480,600,277,216),(640,400,293,196)] {
        app.resize(width,height+chrome);assert_eq!(app.viewport_height(),height);app.set_scroll(30);assert_eq!(app.scroll,30);
        let hit=scene(&app,(x,y),(x+10,y+10));click_link(&mut app,hit);click_control(&mut app,"choice");assert_eq!(editor(&app),preserved);
    }
    let result=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"menu.style.transform='none';menu.style.translate='none';");
    assert_eq!(result.errors,0);app.reflow();scene(&app,(220,160),(230,170));
    assert_eq!([id(&app,"menu"),id(&app,"subject"),id(&app,"choice")],ids);assert_eq!(editor(&app),preserved);
    app.set_scroll(0);native_controls(&app);clean(&app);
}


#[test]
fn zero_z_translate_actual_app_pixels_input_scroll_resize_and_measurement() {
    let fixture=Fixture::new();let source=std::fs::read_to_string(&fixture.0).unwrap()
        .replace("#menu.sheet{","#menu{translate:5vw 5vh;transform:translateZ(-0e5px) translate(calc(5vw + 5%),calc(5vh - 4px))}#menu.sheet{")
        .replace("<div id=destination></div>","<div id=destination style='height:2000px'></div>");
    std::fs::write(&fixture.0,source).unwrap();let mut app=App::new();app.resize(640,480);
    let chrome=480-app.viewport_height();app.resize(640,400+chrome);
    app.set_javascript_enabled(true);app.open(&fixture.0);clean(&app);native_controls(&app);
    assert_eq!(app.viewport_height(),400);
    let signature=|app:&App|format!("{:?}|{:?}",app.page.border_rects,app.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
    for _ in 0..7 {let start=std::time::Instant::now();for _ in 0..3{app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}
    times.sort_unstable();println!("zero-Z translate App: median_us_per_3_reflows={} samples={times:?}",times[3]);
    let m=id(&app,"menu");println!("zero-Z translate observed raw={:?} visual={:?}",app.page.border_rects[m],app.page.visual_border_rects.get(m));
    let before=scene(&app,(293,196),(303,206));let ids=[m,id(&app,"subject"),id(&app,"choice")];
    click_link(&mut app,before);click_control(&mut app,"choice");click_control(&mut app,"neighbor");app.paste("viewport kept");let preserved=editor(&app);
    for(width,height,x,y)in[(640,400,293,196),(480,600,277,216),(640,400,293,196)] {
        app.resize(width,height+chrome);assert_eq!(app.viewport_height(),height);app.set_scroll(30);assert_eq!(app.scroll,30);
        let hit=scene(&app,(x,y),(x+10,y+10));click_link(&mut app,hit);click_control(&mut app,"choice");assert_eq!(editor(&app),preserved);
    }
    let result=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"menu.style.transform='none';menu.style.translate='none';");
    assert_eq!(result.errors,0);app.reflow();scene(&app,(220,160),(230,170));
    assert_eq!([id(&app,"menu"),id(&app,"subject"),id(&app,"choice")],ids);assert_eq!(editor(&app),preserved);
    app.set_scroll(0);native_controls(&app);clean(&app);
}


#[test]
fn absolute_unit_translate_actual_app_pixels_input_scroll_resize_and_measurement() {
    let fixture=Fixture::new();let source=std::fs::read_to_string(&fixture.0).unwrap()
        .replace("#menu.sheet{","#menu{translate:0.125in 3.175mm;transform:translate(calc(0.3175cm + 5vw + 5%),calc(12.7Q + 5vh - 4px))}#menu.sheet{")
        .replace("<div id=destination></div>","<div id=destination style='height:2000px'></div>");
    std::fs::write(&fixture.0,source).unwrap();let mut app=App::new();app.resize(640,480);
    let chrome=480-app.viewport_height();app.resize(640,400+chrome);
    app.set_javascript_enabled(true);app.open(&fixture.0);clean(&app);native_controls(&app);
    assert_eq!(app.viewport_height(),400);
    let signature=|app:&App|format!("{:?}|{:?}",app.page.border_rects,app.page.items);let original=signature(&app);let pixels=app.draw().pixels;let mut times=Vec::new();
    for _ in 0..7 {let start=std::time::Instant::now();for _ in 0..3{app.reflow();}times.push(start.elapsed().as_micros());assert_eq!(signature(&app),original);assert_eq!(app.draw().pixels,pixels);}
    times.sort_unstable();println!("absolute-unit translate App: median_us_per_3_reflows={} samples={times:?}",times[3]);
    let m=id(&app,"menu");println!("absolute-unit translate observed raw={:?} visual={:?}",app.page.border_rects[m],app.page.visual_border_rects.get(m));
    let before=scene(&app,(285,200),(295,210));let ids=[m,id(&app,"subject"),id(&app,"choice")];
    click_link(&mut app,before);click_control(&mut app,"choice");click_control(&mut app,"neighbor");app.paste("viewport kept");let preserved=editor(&app);
    for(width,height,x,y)in[(640,400,285,200),(480,600,277,210),(640,400,285,200)] {
        app.resize(width,height+chrome);assert_eq!(app.viewport_height(),height);app.set_scroll(30);assert_eq!(app.scroll,30);
        let hit=scene(&app,(x,y),(x+10,y+10));click_link(&mut app,hit);click_control(&mut app,"choice");assert_eq!(editor(&app),preserved);
    }
    let result=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"menu.style.transform='none';menu.style.translate='none';");
    assert_eq!(result.errors,0);app.reflow();scene(&app,(220,160),(230,170));
    assert_eq!([id(&app,"menu"),id(&app,"subject"),id(&app,"choice")],ids);assert_eq!(editor(&app),preserved);
    app.set_scroll(0);native_controls(&app);clean(&app);
}
