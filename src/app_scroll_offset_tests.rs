//! Original App proof of live root scroll offsets and actual page movement.
use super::*;
use super::anchor::AnchorDefault;
use crate::scripting::AnchorMouseInput;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "chezcat-scroll-offset-app-{}-{}.html",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::write(&path, r#"<!doctype html><html><head><title>Scroll pending</title><style>
html,body{margin:0;padding:0;background:#ffffff}
body{height:1000px}
#neighbor{display:block;position:fixed;left:20px;top:20px;width:180px;height:32px;margin:0}
#action{display:block;position:fixed;left:220px;top:20px;width:140px;height:32px;margin:0;padding:0}
#box{position:absolute;left:400px;top:200px;width:200px;height:180px;overflow:visible;background:#336699;margin:0;padding:0;border:0}
#subject{display:block;position:absolute;left:20px;top:60px;width:80px;height:24px;background:#cc3300;margin:0;padding:0;border:0}
#top-marker{position:absolute;left:540px;top:0;width:50px;height:40px;background:#9933cc}
#bottom-marker{position:absolute;left:420px;top:900px;width:80px;height:40px;background:#228844}
</style></head><body><form id=f><input id=neighbor name=neighbor value="neighbor seed"><button id=action name=action type=button>Root scroll</button></form><div id=box><a id=subject href=#destination></a></div><div id=top-marker></div><div id=bottom-marker></div><div id=destination></div><script>
var root=document.documentElement,box=document.getElementById('box'),body=document.body;
var stage=0,linkClicks=0,action=document.getElementById('action');
function zeroOffsets(){
 if(body.scrollTop!==0||body.scrollLeft!==0||box.scrollTop!==0||box.scrollLeft!==0||root.scrollLeft!==0)throw 'non-scrollcontainer offsets must stay zero';
}
document.getElementById('subject').addEventListener('click',function(event){
 if(!event.isTrusted||event.currentTarget!==this)throw 'trusted link required';
 event.preventDefault();linkClicks++;document.title='Trusted_link';
});
action.onclick=function(event){
 if(!event.isTrusted||event.currentTarget!==this||this!==action||this.form!==document.getElementById('f'))throw 'trusted owned button required';
 zeroOffsets();
 if(stage===0){
  if(root.scrollTop!==72||linkClicks!==1)throw 'real wheel readback or trusted link';
  document.title='Wheel_read';
 }else if(stage===1){
  if(root.scrollTop!==120)throw 'real App scroll readback';
  root.scrollTop=240;document.title='Script_write';
 }else if(stage===2){
  if(root.scrollTop!==240)throw 'root write readback';
  root.scrollTop=1000000;document.title='Clamped_write';
 }else if(stage===3){
  if(root.scrollTop<=240)throw 'positive clamped readback';
  root.scrollTop=-500;document.title='Clamped_zero';
 }else throw 'unexpected trusted action';
 stage++;
};
document.title='Scroll_ready';
</script></body></html>"#).unwrap();
        Self(path)
    }
    fn open(&self) -> App {
        let mut app = App::new();
        app.resize(640, 480);
        app.set_javascript_enabled(true);
        app.open(&self.0);
        clean(&app);
        app
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn id(app: &App, name: &str) -> usize {
    (0..app.document.nodes.len())
        .find(|&node| app.document.attr(node, "id") == Some(name))
        .unwrap()
}
fn clean(app: &App) {
    assert!(!app.failed && !app.is_loading(), "{}", app.status);
    let scripting = app.scripting.as_ref().unwrap();
    assert_eq!(scripting.error_count(), 0, "{}", scripting.report());
    assert!(!scripting.has_navigation_request());
}
fn click_control(app: &mut App, name: &str) {
    let node = id(app, name);
    let rect = app.page.controls.iter().find(|rect| rect.node == node).unwrap();
    let (x, page_y) = (rect.x + rect.width / 2, rect.y + rect.height / 2);
    assert_eq!(app.page.control_at(x, page_y), Some(node));
    let y = app.content_top() + page_y - app.scroll;
    assert!(y >= app.content_top() && y < app.content_bottom());
    assert!(matches!(app.pointer_down(x, y, false), PlatformAction::None));
    assert!(matches!(app.pointer_up(x, y), PlatformAction::None));
    clean(app);
}
fn editor(app: &App) -> (String, usize, usize, usize, bool, Option<usize>) {
    let control = &app.forms.controls[&id(app, "neighbor")];
    (
        control.value.text(),
        control.value.cursor,
        control.value.anchor,
        control.value.offset,
        control.dirty_value,
        control.owner,
    )
}
fn preserved_controls(app: &App) {
    let neighbor = id(app, "neighbor");
    let action = id(app, "action");
    assert_eq!(app.forms.controls.len(), 2);
    for (node, kind, name) in [(neighbor, Kind::Text, "neighbor"), (action, Kind::Button, "action")] {
        let control = &app.forms.controls[&node];
        assert_eq!(control.kind, kind);
        assert_eq!(control.name, name);
        assert_eq!(control.owner, Some(id(app, "f")));
        assert!(app.page.control_is_fixed(node));
        let rect = app.page.controls.iter().find(|rect| rect.node == node).unwrap();
        assert_eq!(rect.y - app.scroll, 20);
        assert_eq!(app.page.control_at(rect.x + 2, rect.y + 2), Some(node));
    }
    assert_eq!(app.forms.text_default_value(neighbor).unwrap(), "neighbor seed");
}
fn screen_pixel(canvas: &Canvas, x: i32, y: i32) -> u32 {
    assert!(x >= 0 && y >= 0 && (x as usize) < canvas.width && (y as usize) < canvas.height);
    canvas.pixels[y as usize * canvas.width + x as usize]
}
fn link_point(app: &App) -> (i32, i32) {
    let rect = app.page.border_rects[id(app, "subject")].unwrap();
    assert_eq!((rect.x, rect.y, rect.width, rect.height), (420, 260, 80, 24));
    (rect.x + rect.width / 2, app.content_top() + rect.y + rect.height / 2 - app.scroll)
}
fn visible_link(app: &App) -> (i32, i32) {
    let point = link_point(app);
    assert!(point.1 >= app.content_top() && point.1 < app.content_bottom());
    assert_eq!(app.page.link_node_at(point.0, point.1 - app.content_top() + app.scroll), Some(id(app, "subject")));
    assert!(app.anchor_hit(point.0, point.1, 0).is_some());
    assert_eq!(screen_pixel(&app.draw(), point.0, point.1), 0xcc3300);
    point
}
fn readback(app: &mut App, expected: i32) {
    // Compare the real VM read against independently observed App scroll.
    assert_eq!(app.scroll, expected);
    assert!(expected >= 0);
    let source = format!(
        "if(document.documentElement.scrollTop!=={expected}||document.documentElement.scrollTop<0)throw 'live CSS pixel root read';zeroOffsets();"
    );
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms, &source);
    assert_eq!(result.errors, 0, "{}", page.report());
    assert!(!result.layout_changed, "Read-only offset access must not mutate layout");
    clean(app);
}

#[test]
fn scroll_offsets_actual_app_wheel_root_write_pixels_trusted_hit_preserve_editor() {
    let fixture = Fixture::new();
    let mut app = fixture.open();
    assert_eq!(app.document.title, "Scroll_ready");
    assert_eq!(app.zoom, 1.0);
    assert_eq!(app.scroll, 0);
    let raw = app.raw.clone();
    let location = app.location.clone();
    let history = (app.history_index, app.history.len());
    preserved_controls(&app);
    let original_link = visible_link(&app);
    let top = app.content_top();
    let canvas = app.draw();
    assert_eq!(screen_pixel(&canvas, 550, top + 10), 0x9933cc);
    let chrome = screen_pixel(&canvas, 550, top - 1);
    let box_rect = app.page.border_rects[id(&app, "box")].unwrap();
    assert_eq!((box_rect.x, box_rect.y, box_rect.width, box_rect.height), (400, 200, 200, 180));
    assert!(app.max_scroll() > 240 && app.max_scroll() < 1_000_000);

    click_control(&mut app, "neighbor");
    assert!(matches!(app.key(0x41, true, false, false), PlatformAction::None));
    app.paste("neighbor kept");
    assert!(matches!(app.key(0x24, false, false, false), PlatformAction::None));
    for _ in 0..2 {
        assert!(matches!(app.key(0x27, false, false, false), PlatformAction::None));
    }
    for _ in 0..3 {
        assert!(matches!(app.key(0x27, false, true, false), PlatformAction::None));
    }
    clean(&app);
    let preserved = editor(&app);
    assert_eq!((preserved.0.as_str(), preserved.1, preserved.2), ("neighbor kept", 5, 2));
    assert!(preserved.4);

    app.wheel(-120, false);
    assert_eq!(app.scroll, 72);
    let moved_link = visible_link(&app);
    assert_eq!(moved_link, (original_link.0, original_link.1 - 72));
    let canvas = app.draw();
    assert_eq!(screen_pixel(&canvas, 550, top + 10), 0xffffff);
    assert_eq!(screen_pixel(&canvas, 550, top - 1), chrome);
    assert_eq!(screen_pixel(&canvas, original_link.0, original_link.1), 0x336699);
    assert!(app.anchor_hit(original_link.0, original_link.1, 0).is_none());
    let (action, hit) = app.primary_anchor_down(moved_link.0, moved_link.1, false);
    assert!(matches!(action, PlatformAction::None));
    let hit = hit.expect("Real primary down must capture the moved visible anchor");
    assert!(app.anchor_hit_valid(&hit, moved_link.0, moved_link.1, false, 0));
    app.pointer_cancel();
    let input = AnchorMouseInput {
        screen_x: f64::from(moved_link.0),
        screen_y: f64::from(moved_link.1),
        ..AnchorMouseInput::default()
    };
    assert!(matches!(
        app.activate_anchor(hit, moved_link.0, moved_link.1, false, input).unwrap(),
        AnchorDefault::Cancelled
    ));
    assert!(matches!(app.drag, Drag::None));
    clean(&app);
    assert_eq!(app.document.title, "Trusted_link");
    assert_eq!(app.scroll, 72);
    assert_eq!(editor(&app), preserved);
    click_control(&mut app, "action");
    assert_eq!(app.document.title, "Wheel_read");
    readback(&mut app, 72);
    preserved_controls(&app);

    app.scroll_by(48);
    assert_eq!(app.scroll, 120);
    let before_write = visible_link(&app);
    click_control(&mut app, "action");
    assert_eq!(app.document.title, "Script_write");
    readback(&mut app, 240);
    let after_write = visible_link(&app);
    assert_eq!(after_write, (before_write.0, before_write.1 - 120));
    assert!(app.anchor_hit(before_write.0, before_write.1, 0).is_none());
    assert_eq!(screen_pixel(&app.draw(), before_write.0, before_write.1), 0xffffff);
    assert_eq!(editor(&app), preserved);
    preserved_controls(&app);

    let max = app.max_scroll();
    click_control(&mut app, "action");
    assert_eq!(app.document.title, "Clamped_write");
    readback(&mut app, max);
    let clipped = link_point(&app);
    assert!(clipped.1 < app.content_top());
    assert!(app.anchor_hit(clipped.0, clipped.1, 0).is_none());
    let bottom = app.page.border_rects[id(&app, "bottom-marker")].unwrap();
    assert_eq!((bottom.x, bottom.y, bottom.width, bottom.height), (420, 900, 80, 40));
    let bottom_y = app.content_top() + bottom.y + 10 - app.scroll;
    assert!(bottom_y >= app.content_top() && bottom_y < app.content_bottom());
    assert_eq!(screen_pixel(&app.draw(), 450, bottom_y), 0x228844);
    assert_eq!(editor(&app), preserved);
    preserved_controls(&app);

    click_control(&mut app, "action");
    assert_eq!(app.document.title, "Clamped_zero");
    readback(&mut app, 0);
    assert_eq!(visible_link(&app), original_link);
    let canvas = app.draw();
    assert_eq!(screen_pixel(&canvas, 550, top + 10), 0x9933cc);
    assert_eq!(screen_pixel(&canvas, 550, top - 1), chrome);
    assert_eq!(editor(&app), preserved);
    preserved_controls(&app);
    assert_eq!(app.raw, raw);
    assert_eq!(app.location, location);
    assert_eq!((app.history_index, app.history.len()), history);
    clean(&app);
}

#[test]
fn scroll_offsets_actual_app_resources_timer_keeps_report_position_and_restores_scrolled_document() {
    let fixture = Fixture::new();
    let mut app = fixture.open();
    let raw = app.raw.clone();
    let location = app.location.clone();
    let history = (app.history_index, app.history.len());
    preserved_controls(&app);
    visible_link(&app);
    click_control(&mut app, "neighbor");
    assert!(matches!(app.key(0x41, true, false, false), PlatformAction::None));
    app.paste("neighbor kept");
    clean(&app);
    let preserved = editor(&app);
    assert_eq!(preserved.0, "neighbor kept");
    assert!(preserved.4);
    app.scroll_by(72);
    readback(&mut app, 72);

    // This real timer changes no DOM or CSS. Its scroll effect must survive
    // the Resources snapshot refresh independently of report scrolling.
    let page = app.scripting.as_mut().unwrap();
    let outcome = page.console_eval(&mut app.document, &mut app.forms,
        "var resourceTimerFired=0;setTimeout(function(){document.documentElement.scrollTop=240;resourceTimerFired++;},0);");
    assert_eq!(outcome.errors, 0, "{}", page.report());
    assert!(!outcome.layout_changed);
    app.show_resources();
    assert!(matches!(app.view, View::Resources));
    assert!(app.max_scroll() >= 48);
    app.scroll_by(48);
    let report_scroll = app.scroll;
    assert_eq!(report_scroll, 48);
    assert_eq!(app.page_scroll, 72);
    assert!(app.poll_script_timer());
    clean(&app);
    assert!(matches!(app.view, View::Resources));
    assert_eq!(app.scroll, report_scroll);
    assert_eq!(app.page_scroll, 240);
    let page = app.scripting.as_mut().unwrap();
    let outcome = page.console_eval(&mut app.document, &mut app.forms,
        "if(resourceTimerFired!==1||document.documentElement.scrollTop!==240)throw 'Resources timer must retain live document scroll';zeroOffsets();");
    assert_eq!(outcome.errors, 0, "{}", page.report());
    assert!(!outcome.layout_changed);
    assert_eq!(editor(&app), preserved);

    app.show_resources();
    assert!(matches!(app.view, View::Page));
    readback(&mut app, 240);
    let link = visible_link(&app);
    assert_eq!(link.1, app.content_top() + 32);
    assert_eq!(editor(&app), preserved);
    preserved_controls(&app);
    assert_eq!(app.raw, raw);
    assert_eq!(app.location, location);
    assert_eq!((app.history_index, app.history.len()), history);
    clean(&app);
}

#[test]
fn scroll_offsets_actual_app_real_media_seek_callback_settles_before_later_wheel() {
    struct MediaSource(PathBuf);
    impl Drop for MediaSource {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let fixture = Fixture::new();
    let media_source = MediaSource(fixture.0.with_extension("ivf"));
    std::fs::write(&media_source.0, include_bytes!("../tools/fixtures/scene-intra.ivf")).unwrap();
    let source = std::fs::read_to_string(&fixture.0).unwrap();
    let source = source.replacen("</body>", &format!(
        "<video id=scroll-media src='{}' width=32 height=24 style='position:absolute;left:10px;top:600px'></video></body>",
        media_source.0.file_name().unwrap().to_str().unwrap()
    ), 1);
    std::fs::write(&fixture.0, source).unwrap();
    let mut app = App::new();
    app.resize(640, 480);
    app.set_javascript_enabled(true);
    app.open(&fixture.0);
    app.wait_for_load();
    clean(&app);
    let player = app.media.as_ref().expect("Actual local VIDEO must be admitted");
    assert_eq!(player.node, id(&app, "scroll-media"));
    preserved_controls(&app);
    visible_link(&app);
    click_control(&mut app, "neighbor");
    assert!(matches!(app.key(0x41, true, false, false), PlatformAction::None));
    app.paste("neighbor kept");
    clean(&app);
    let preserved = editor(&app);
    let raw = app.raw.clone();
    let location = app.location.clone();
    let history = (app.history_index, app.history.len());

    let page = app.scripting.as_mut().unwrap();
    let outcome = page.console_eval(&mut app.document, &mut app.forms, r#"
var scrollVideo=document.getElementById('scroll-media'),seekScrollCalls=0;
if(scrollVideo.readyState!==4||!scrollVideo.paused||scrollVideo.seeking||scrollVideo.currentTime!==0)throw 'real local media must be ready and paused';
scrollVideo.addEventListener('seeking',function(event){
 if(!event.isTrusted||event.target!==scrollVideo||event.currentTarget!==this||this!==scrollVideo)throw 'real media seek callback required';
 document.documentElement.scrollTop=240;seekScrollCalls++;
});
scrollVideo.currentTime=1.25;
if(!scrollVideo.seeking||!scrollVideo.paused||scrollVideo.currentTime!==1.25)throw 'real paused seek must be admitted';
"#);
    assert_eq!(outcome.errors, 0, "{}", page.report());
    assert!(!outcome.layout_changed);
    assert!(app.scripting.as_ref().unwrap().has_media_tasks());
    let layout_before = app.stage_report().split_whitespace()
        .find(|field| field.starts_with("layout=")).unwrap().to_owned();
    let dom_before = app.scripting.as_ref().unwrap().dom_commit_generation();

    // The normal App timer path consumes the actual Seek control and emits
    // its media task. No manually queued event or fabricated decoder result.
    assert!(app.poll_page_timer());
    clean(&app);
    // Pending native media tasks can wake the event loop after this event.
    // The scroll must result from the trusted listener within this turn.
    assert!(app.scripting.as_ref().unwrap().report().lines().any(|line|
        line == "0 pending timer(s), 0 timer callback(s) executed."));
    assert_eq!(app.scripting.as_ref().unwrap().dom_commit_generation(), dom_before);
    assert_eq!(app.stage_report().split_whitespace()
        .find(|field| field.starts_with("layout=")).unwrap(), layout_before);
    readback(&mut app, 240);
    visible_link(&app);
    let page = app.scripting.as_mut().unwrap();
    let outcome = page.console_eval(&mut app.document, &mut app.forms,
        "if(seekScrollCalls!==1)throw 'seek callback must run once before input';");
    assert_eq!(outcome.errors, 0, "{}", page.report());
    assert!(!outcome.layout_changed);

    app.wheel(-120, false);
    readback(&mut app, 312);
    app.poll_load();
    readback(&mut app, 312);
    let old_link = link_point(&app);
    assert!(old_link.1 < app.content_top());
    assert!(app.anchor_hit(old_link.0, old_link.1, 0).is_none());
    assert_eq!(screen_pixel(&app.draw(), 460, app.content_top() + 10), 0x336699);
    assert_eq!(editor(&app), preserved);
    preserved_controls(&app);
    assert_eq!(app.raw, raw);
    assert_eq!(app.location, location);
    assert_eq!((app.history_index, app.history.len()), history);
    clean(&app);
}

#[test]
fn scroll_into_view_actual_app_reveals_distant_element() {
    let fixture = Fixture::new();
    let mut app = fixture.open();
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "action.onclick=function(){document.getElementById('bottom-marker').scrollIntoView();document.title='Revealed';};");
    assert_eq!(result.errors, 0, "{}", page.report());
    assert_eq!(app.scroll, 0);
    click_control(&mut app, "action");
    assert_eq!(app.document.title, "Revealed");
    assert!(app.scroll > 0, "distant element must move into the viewport");
    let rect = app.page.border_rects[id(&app, "bottom-marker")].unwrap();
    let screen_y = app.content_top() + rect.y - app.scroll;
    assert!(screen_y >= app.content_top() && screen_y < app.content_bottom());
    assert_eq!(screen_pixel(&app.draw(), rect.x + 5, screen_y + 5), 0x228844);
    let start_scroll = app.scroll;
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "action.onclick=function(){document.getElementById('bottom-marker').scrollIntoView(false);document.title='End';};");
    assert_eq!(result.errors, 0, "{}", page.report());
    click_control(&mut app, "action");
    assert_eq!(app.document.title, "End");
    assert!(app.scroll < start_scroll);
    let bottom = app.content_top() + rect.y + rect.height - app.scroll;
    assert_eq!(bottom, app.content_bottom(), "boolean false aligns the measured end");

    let end_scroll = app.scroll;
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "action.onclick=function(){action.scrollIntoView();document.title='Fixed';};");
    assert_eq!(result.errors, 0, "{}", page.report());
    click_control(&mut app, "action");
    assert_eq!(app.document.title, "Fixed");
    assert_eq!(app.scroll, end_scroll, "fixed element does not move the root viewport");

    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "var spare=document.createElement('div');spare.scrollIntoView();");
    assert_eq!(result.errors, 0, "{}", page.report());
    assert_eq!(app.scroll, end_scroll, "detached element has no scroll box");
}

#[test]
fn scroll_into_view_options_actual_app_aligns_end() {
    let fixture = Fixture::new();
    let mut app = fixture.open();
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "action.onclick=function(){document.getElementById('bottom-marker').scrollIntoView({block:'end'});document.title='Options end';};");
    assert_eq!(result.errors, 0, "{}", page.report());
    click_control(&mut app, "action");
    assert_eq!(app.document.title, "Options end");
    let rect = app.page.border_rects[id(&app, "bottom-marker")].unwrap();
    let bottom = app.content_top() + rect.y + rect.height - app.scroll;
    assert_eq!(bottom, app.content_bottom());
    assert_eq!(screen_pixel(&app.draw(), rect.x + 5, bottom - 5), 0x228844);
}

#[test]
fn scroll_into_view_options_actual_app_alignment_matrix() {
    let fixture = Fixture::new();
    let html = std::fs::read_to_string(&fixture.0).unwrap();
    assert!(html.contains("body{height:1000px}"));
    std::fs::write(&fixture.0, html.replace("body{height:1000px}", "body{height:1600px}")).unwrap();
    let mut app = fixture.open();
    let marker = id(&app, "bottom-marker");
    let rect = app.page.border_rects[marker].unwrap();
    let viewport_height = app.content_bottom() - app.content_top();
    for (block, expected) in [
        ("start", rect.y),
        ("end", rect.y + rect.height - viewport_height),
        ("center", rect.y + rect.height / 2 - viewport_height / 2),
    ] {
        let script = format!(
            "action.onclick=function(){{document.getElementById('bottom-marker').scrollIntoView({{block:'{block}'}});document.title='{block}';}};"
        );
        let page = app.scripting.as_mut().unwrap();
        let result = page.console_eval(&mut app.document, &mut app.forms, &script);
        assert_eq!(result.errors, 0, "{}", page.report());
        click_control(&mut app, "action");
        assert_eq!(app.document.title, block);
        assert_eq!(app.scroll, expected, "{block} root alignment");
        let screen_y = app.content_top() + rect.y - app.scroll;
        assert!(screen_y < app.content_bottom() && screen_y + rect.height > app.content_top());
        assert_eq!(screen_pixel(&app.draw(), rect.x + 5, screen_y + 5), 0x228844);
    }
    let centered_scroll = app.scroll;
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "action.onclick=function(){document.getElementById('bottom-marker').scrollIntoView({block:'nearest'});document.title='nearest';};");
    assert_eq!(result.errors, 0, "{}", page.report());
    click_control(&mut app, "action");
    assert_eq!(app.document.title, "nearest");
    assert_eq!(app.scroll, centered_scroll, "nearest keeps an already visible marker");

    // The VM must Get declared dictionary members once, in order, before
    // the scroll and convert an object-valued block through its string hint.
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms, r#"
var seen='',coercions=0;
action.onclick=function(){
 document.getElementById('bottom-marker').scrollIntoView({
  get behavior(){seen+='b';return 'auto';},
  get block(){seen+='l';return {toString:function(){coercions++;return 'end';}};},
  get inline(){seen+='i';return 'nearest';},
  get container(){seen+='c';return 'all';},
  get unrelated(){throw 'unrelated option must not be read';}
 });
 document.title=seen+coercions;
};
"#);
    assert_eq!(result.errors, 0, "{}", page.report());
    click_control(&mut app, "action");
    assert_eq!(app.document.title, "blic1");
    let end_scroll = app.scroll;
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms, r#"
var target=document.getElementById('bottom-marker'),caught=false;
try{target.scrollIntoView({block:'bogus'});}catch(error){caught=error.name==='TypeError';}
if(!caught)throw 'invalid block must throw TypeError';
"#);
    assert_eq!(result.errors, 0, "{}", page.report());
    assert_eq!(app.scroll, end_scroll, "invalid option cannot change scroll");
}

#[test]
fn nested_vertical_panel_actual_app_click_reveals_painted_link() {
    let fixture = Fixture::new();
    let html = std::fs::read_to_string(&fixture.0).unwrap();
    assert!(html.contains("overflow:visible;background:#336699"));
    assert!(html.contains("<div id=box><a id=subject"));
    let html = html.replace("overflow:visible;background:#336699",
        "overflow:auto;background:#336699");
    let html = html.replace("<div id=box><a id=subject",
        "<div id=box><div style='height:420px'></div><a id=subject");
    std::fs::write(&fixture.0, html).unwrap();
    let mut app = fixture.open();
    let subject = id(&app, "subject");
    let box_node = id(&app, "box");
    let top = app.content_top();
    assert_eq!(screen_pixel(&app.draw(), 430, top + 265), 0xcc3300);
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "action.onclick=function(){if(box.scrollHeight<400)throw 'panel extent';box.scrollTop=40;document.title='Panel_scrolled';};");
    assert_eq!(result.errors, 0, "{}", page.report());
    click_control(&mut app, "action");
    assert_eq!(app.document.title, "Panel_scrolled");
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "if(box.scrollTop!==40)throw 'panel readback';");
    assert_eq!(result.errors, 0, "{}", page.report());
    assert_eq!(app.page.link_node_at(430, 225), Some(subject));
    assert_eq!(screen_pixel(&app.draw(), 430, top + 225), 0xcc3300);
    assert_eq!(screen_pixel(&app.draw(), 430, top + 265), 0x336699);
    assert_eq!(box_node, id(&app, "box"));
    let (action, hit) = app.primary_anchor_down(430, top + 225, false);
    assert!(matches!(action, PlatformAction::None));
    let hit = hit.expect("Moved panel link must be pointer reachable");
    assert!(app.anchor_hit_valid(&hit, 430, top + 225, false, 0));
    app.pointer_cancel();
    let input = AnchorMouseInput {
        screen_x: 430.0, screen_y: f64::from(top + 225),
        ..AnchorMouseInput::default()
    };
    assert!(matches!(
        app.activate_anchor(hit, 430, top + 225, false, input).unwrap(),
        AnchorDefault::Cancelled
    ));
    assert_eq!(app.document.title, "Trusted_link");
    app.resize(641, 480);
    assert_eq!(app.page.link_node_at(430, 225), Some(subject));
    assert_eq!(screen_pixel(&app.draw(), 430, top + 225), 0xcc3300);
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "if(box.scrollTop!==40||linkClicks!==1)throw 'panel reflow or trusted click';");
    assert_eq!(result.errors, 0, "{}", page.report());
    app.scroll_by(20);
    assert_eq!(app.page.link_node_at(430, 225), Some(subject));
    assert_eq!(screen_pixel(&app.draw(), 430, top + 205), 0xcc3300);
    preserved_controls(&app);
}

#[test]
fn nested_panel_wheel_actual_app_routes_and_chains_at_edge() {
    let fixture = Fixture::new();
    let html = std::fs::read_to_string(&fixture.0).unwrap()
        .replace("overflow:visible;background:#336699", "overflow:auto;background:#336699")
        .replace("<div id=box><a id=subject",
            "<div id=box><div style='height:420px'></div><a id=subject");
    std::fs::write(&fixture.0, html).unwrap();
    let mut app = fixture.open();
    let panel = id(&app, "box");
    let link = id(&app, "subject");
    let top = app.content_top();
    assert_eq!(app.scroll, 0);
    assert_eq!(screen_pixel(&app.draw(), 430, top + 265), 0xcc3300);
    assert!(app.page.scroll_heights[panel].unwrap() >= 420);
    app.wheel_at(430, top + 225, -40, false, false);
    assert_eq!(app.scroll, 0, "Wheel over panel must leave root still");
    assert_eq!(app.page.nested_scrolls().get(&panel), Some(&24));
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "var link=document.getElementById('subject');if(box.scrollTop!==24||link.getBoundingClientRect().y-box.getBoundingClientRect().y!==36)throw 'wheel panel CSSOM geometry';");
    assert_eq!(result.errors, 0, "{}", page.report());
    assert_eq!(app.page.link_node_at(430, 241), Some(link));
    assert_eq!(screen_pixel(&app.draw(), 430, top + 241), 0xcc3300);
    assert_eq!(screen_pixel(&app.draw(), 430, top + 265), 0x336699);
    let maximum = app.page.scroll_heights[panel].unwrap()
        - app.page.client_boxes[panel].unwrap().height;
    for _ in 0..20 {
        if app.scroll != 0 { break; }
        app.wheel_at(430, top + 225, -40, false, false);
    }
    assert_eq!(app.page.nested_scrolls().get(&panel), Some(&maximum));
    assert!(app.scroll > 0, "Remaining wheel movement must chain to root");
    let root_before_outside = app.scroll;
    app.wheel_at(100, top + 225, -40, false, false);
    assert_eq!(app.scroll, root_before_outside + 24);
    preserved_controls(&app);
}

#[test]
fn nested_panel_wheel_actual_app_prefers_inner_then_outer_then_root() {
    let fixture = Fixture::new();
    let html = std::fs::read_to_string(&fixture.0).unwrap()
        .replace("overflow:visible;background:#336699", "overflow:auto;background:#336699")
        .replace("<div id=box><a id=subject",
            "<div id=box><div id=inner style='margin-left:10px;margin-top:10px;width:140px;height:100px;overflow:auto;background:#88aa44'><div style='height:300px'></div></div><div style='height:420px'></div><a id=subject");
    std::fs::write(&fixture.0, html).unwrap();
    let mut app = fixture.open();
    let outer = id(&app, "box");
    let inner = id(&app, "inner");
    let top = app.content_top();
    assert!(app.page.scroll_heights[inner].unwrap() >= 300);
    app.wheel_at(430, top + 225, -40, false, false);
    assert_eq!(app.page.nested_scrolls().get(&inner), Some(&24));
    assert_eq!(app.page.nested_scrolls().get(&outer), None);
    assert_eq!(app.scroll, 0);
    for _ in 0..20 {
        if app.page.nested_scrolls().contains_key(&outer) { break; }
        app.wheel_at(430, top + 225, -40, false, false);
    }
    let inner_max = app.page.scroll_heights[inner].unwrap()
        - app.page.client_boxes[inner].unwrap().height;
    assert_eq!(app.page.nested_scrolls().get(&inner), Some(&inner_max));
    assert!(app.page.nested_scrolls().get(&outer).copied().unwrap_or(0) > 0);
    assert_eq!(app.scroll, 0);
    for _ in 0..40 {
        if app.scroll > 0 { break; }
        app.wheel_at(430, top + 225, -40, false, false);
    }
    let outer_max = app.page.scroll_heights[outer].unwrap()
        - app.page.client_boxes[outer].unwrap().height;
    assert_eq!(app.page.nested_scrolls().get(&outer), Some(&outer_max));
    assert!(app.scroll > 0);
}

#[test]
fn nested_panel_wheel_without_script_survives_resize() {
    let fixture = Fixture::new();
    let html = std::fs::read_to_string(&fixture.0).unwrap()
        .replace("overflow:visible;background:#336699", "overflow:auto;background:#336699")
        .replace("<div id=box><a id=subject",
            "<div id=box><div style='height:420px'></div><a id=subject");
    std::fs::write(&fixture.0, html).unwrap();
    let mut app = App::new();
    app.resize(640, 480);
    app.open(&fixture.0);
    assert!(!app.failed && !app.is_loading(), "{}", app.status);
    let panel = id(&app, "box");
    let top = app.content_top();
    app.wheel_at(430, top + 225, -40, false, false);
    assert_eq!(app.page.nested_scrolls().get(&panel), Some(&24));
    assert_eq!(app.scroll, 0);
    app.resize(641, 480);
    assert_eq!(app.page.nested_scrolls().get(&panel), Some(&24));
    assert_eq!(screen_pixel(&app.draw(), 430, top + 241), 0xcc3300);
}

#[test]
fn nested_panel_scroll_into_view_actual_app_chains_to_root_when_needed() {
    let fixture = Fixture::new();
    let html = std::fs::read_to_string(&fixture.0).unwrap()
        .replace("overflow:visible;background:#336699", "overflow:auto;background:#336699")
        .replace("left:20px;top:60px;width:80px", "left:20px;top:260px;width:80px")
        .replace("<a id=subject href=#destination></a>",
            "<a id=subject href=#destination></a><div style='position:absolute;top:800px;width:1px;height:20px'></div>");
    std::fs::write(&fixture.0, html).unwrap();
    let mut app = fixture.open();
    let panel = id(&app, "box");
    let subject = id(&app, "subject");
    let top = app.content_top();
    assert_eq!(app.scroll, 0);
    assert_eq!(screen_pixel(&app.draw(), 430, top + 212), 0x336699);
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "action.onclick=function(){document.getElementById('subject').scrollIntoView({block:'nearest'});document.title='Panel_revealed';};");
    assert_eq!(result.errors, 0, "{}", page.report());
    click_control(&mut app, "action");
    assert_eq!(app.document.title, "Panel_revealed");
    // The page area is 14 pixels taller under the lower toolbar, so the root
    // has 14 pixels less to move.
    assert_eq!(app.scroll, 20, "Root also moves when the revealed link extends below its viewport");
    assert_eq!(app.page.nested_scrolls().get(&panel), Some(&104));
    assert_eq!(app.page.link_node_at(430, 368), Some(subject));
    assert_eq!(screen_pixel(&app.draw(), 430, top + 368 - app.scroll), 0xcc3300);
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "if(box.scrollTop!==104||document.getElementById('subject').getBoundingClientRect().y-box.getBoundingClientRect().y!==156)throw 'nested reveal geometry';");
    assert_eq!(result.errors, 0, "{}", page.report());
}

#[test]
fn nested_panel_scroll_into_view_nearest_keeps_visible_root_still() {
    let fixture = Fixture::new();
    let html = std::fs::read_to_string(&fixture.0).unwrap()
        .replace("overflow:visible;background:#336699", "overflow:auto;background:#336699")
        .replace("left:400px;top:200px;width:200px", "left:400px;top:100px;width:200px")
        .replace("left:20px;top:60px;width:80px", "left:20px;top:260px;width:80px")
        .replace("<a id=subject href=#destination></a>",
            "<a id=subject href=#destination></a><div style='position:absolute;top:800px;width:1px;height:20px'></div>");
    std::fs::write(&fixture.0, html).unwrap();
    let mut app = fixture.open();
    let panel = id(&app, "box");
    let subject = id(&app, "subject");
    let top = app.content_top();
    assert_eq!(screen_pixel(&app.draw(), 430, top + 112), 0x336699);
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "action.onclick=function(){document.getElementById('subject').scrollIntoView({block:'nearest'});document.title='Panel_revealed';};");
    assert_eq!(result.errors, 0, "{}", page.report());
    click_control(&mut app, "action");
    assert_eq!(app.document.title, "Panel_revealed");
    assert_eq!(app.scroll, 0);
    assert_eq!(app.page.nested_scrolls().get(&panel), Some(&104));
    assert_eq!(app.page.link_node_at(430, 268), Some(subject));
    assert_eq!(screen_pixel(&app.draw(), 430, top + 268), 0xcc3300);
    let (action, hit) = app.primary_anchor_down(430, top + 268, false);
    assert!(matches!(action, PlatformAction::None));
    let hit = hit.expect("Revealed panel link must be pointer reachable");
    assert!(app.anchor_hit_valid(&hit, 430, top + 268, false, 0));
    app.pointer_cancel();
    let input = AnchorMouseInput {
        screen_x: 430.0, screen_y: f64::from(top + 268),
        ..AnchorMouseInput::default()
    };
    assert!(matches!(
        app.activate_anchor(hit, 430, top + 268, false, input).unwrap(),
        AnchorDefault::Cancelled
    ));
    assert_eq!(app.document.title, "Trusted_link");
}

#[test]
fn nested_horizontal_panel_scroll_into_view_reveals_trusted_link() {
    let fixture = Fixture::new();
    let html = std::fs::read_to_string(&fixture.0).unwrap()
        .replace("left:400px;top:200px;width:200px", "left:400px;top:100px;width:200px")
        .replace("overflow:visible;background:#336699", "overflow:auto;background:#336699")
        .replace("left:20px;top:60px;width:80px", "left:220px;top:260px;width:80px")
        .replace("<a id=subject href=#destination></a>",
            "<a id=subject href=#destination></a><div style='position:absolute;top:800px;width:1px;height:20px'></div>");
    std::fs::write(&fixture.0, html).unwrap();
    let mut app = fixture.open();
    let panel = id(&app, "box");
    let subject = id(&app, "subject");
    let top = app.content_top();
    assert_eq!(screen_pixel(&app.draw(), 520, top + 256), 0x336699);
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "action.onclick=function(){document.getElementById('subject').scrollIntoView({block:'nearest',inline:'nearest',container:'nearest'});document.title='Panel_revealed';};");
    assert_eq!(result.errors, 0, "{}", page.report());
    click_control(&mut app, "action");
    assert_eq!(app.document.title, "Panel_revealed");
    assert_eq!(app.scroll, 0);
    assert_eq!(app.page.nested_scrolls_x().get(&panel), Some(&100));
    assert_eq!(app.page.nested_scrolls().get(&panel), Some(&104));
    assert_eq!(app.page.link_node_at(520, 256), Some(subject));
    assert_eq!(screen_pixel(&app.draw(), 520, top + 256), 0xcc3300);
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "if(box.scrollLeft!==100||box.scrollTop!==104||root.scrollTop!==0||document.getElementById('subject').getBoundingClientRect().x!==520)throw 'horizontal panel reveal geometry';");
    assert_eq!(result.errors, 0, "{}", page.report());
    let (action, hit) = app.primary_anchor_down(520, top + 256, false);
    assert!(matches!(action, PlatformAction::None));
    let hit = hit.expect("Horizontally revealed panel link must be pointer reachable");
    assert!(app.anchor_hit_valid(&hit, 520, top + 256, false, 0));
    app.pointer_cancel();
    let input = AnchorMouseInput { screen_x: 520.0, screen_y: f64::from(top + 256),
        ..AnchorMouseInput::default() };
    assert!(matches!(app.activate_anchor(hit, 520, top + 256, false, input).unwrap(),
        AnchorDefault::Cancelled));
    assert_eq!(app.document.title, "Trusted_link");
}

#[test]
fn horizontal_panel_explicit_inline_alignment_reveals_trusted_link() {
    let fixture = Fixture::new();
    let html = std::fs::read_to_string(&fixture.0).unwrap()
        .replace("left:400px;top:200px;width:200px", "left:400px;top:100px;width:200px")
        .replace("overflow:visible;background:#336699", "overflow:auto;background:#336699")
        .replace("left:20px;top:60px;width:80px", "left:220px;top:60px;width:80px")
        .replace("<a id=subject href=#destination></a>",
            "<a id=subject href=#destination></a><div style='position:absolute;left:600px;top:0;width:10px;height:10px'></div>");
    std::fs::write(&fixture.0, html).unwrap();
    let mut app = fixture.open();
    let panel = id(&app, "box");
    let subject = id(&app, "subject");
    let top = app.content_top();
    assert_eq!(screen_pixel(&app.draw(), 520, top + 160), 0x336699);
    for (inline, offset, target_x) in [
        ("start", 220, 400), ("center", 160, 460), ("end", 100, 520)
    ] {
        let script = format!(
            "action.onclick=function(){{document.getElementById('subject').scrollIntoView({{block:'nearest',inline:'{inline}',container:'nearest'}});document.title='Aligned_{inline}';}};"
        );
        let page = app.scripting.as_mut().unwrap();
        let result = page.console_eval(&mut app.document, &mut app.forms, &script);
        assert_eq!(result.errors, 0, "{}", page.report());
        click_control(&mut app, "action");
        assert_eq!(app.document.title, format!("Aligned_{inline}"));
        assert_eq!(app.page.nested_scrolls_x().get(&panel), Some(&offset));
        assert_eq!(app.page.nested_scrolls().get(&panel), None);
        assert_eq!(app.scroll, 0);
        assert_eq!(app.page.link_node_at(target_x + 10, 160), Some(subject));
        assert_eq!(screen_pixel(&app.draw(), target_x + 10, top + 160), 0xcc3300);
        let source = format!(
            "if(box.scrollLeft!=={offset}||box.scrollTop!==0||root.scrollTop!==0||document.getElementById('subject').getBoundingClientRect().x!=={target_x})throw 'inline alignment geometry';"
        );
        let page = app.scripting.as_mut().unwrap();
        let result = page.console_eval(&mut app.document, &mut app.forms, &source);
        assert_eq!(result.errors, 0, "{}", page.report());
    }
    let (action, hit) = app.primary_anchor_down(530, top + 160, false);
    assert!(matches!(action, PlatformAction::None));
    let hit = hit.expect("Explicitly aligned link must be pointer reachable");
    assert!(app.anchor_hit_valid(&hit, 530, top + 160, false, 0));
    app.pointer_cancel();
    let input = AnchorMouseInput { screen_x: 530.0, screen_y: f64::from(top + 160),
        ..AnchorMouseInput::default() };
    assert!(matches!(app.activate_anchor(hit, 530, top + 160, false, input).unwrap(),
        AnchorDefault::Cancelled));
    assert_eq!(app.document.title, "Trusted_link");
}

#[test]
fn horizontal_only_panel_scroll_into_view_moves_x_without_y_or_root() {
    let fixture = Fixture::new();
    let html = std::fs::read_to_string(&fixture.0).unwrap()
        .replace("left:400px;top:200px;width:200px", "left:400px;top:100px;width:200px")
        .replace("overflow:visible;background:#336699", "overflow:auto;background:#336699")
        .replace("left:20px;top:60px;width:80px", "left:220px;top:60px;width:80px");
    std::fs::write(&fixture.0, html).unwrap();
    let mut app = fixture.open();
    let panel = id(&app, "box");
    let subject = id(&app, "subject");
    let top = app.content_top();
    assert_eq!(screen_pixel(&app.draw(), 520, top + 160), 0x336699);
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "action.onclick=function(){document.getElementById('subject').scrollIntoView({block:'nearest',container:'nearest'});document.title='Horizontal_only_revealed';};");
    assert_eq!(result.errors, 0, "{}", page.report());
    click_control(&mut app, "action");
    assert_eq!(app.document.title, "Horizontal_only_revealed");
    assert_eq!(app.scroll, 0);
    assert_eq!(app.page.nested_scrolls_x().get(&panel), Some(&100));
    assert_eq!(app.page.nested_scrolls().get(&panel), None);
    assert_eq!(app.page.link_node_at(520, 160), Some(subject));
    assert_eq!(screen_pixel(&app.draw(), 520, top + 160), 0xcc3300);
}

#[test]
fn nearest_scroll_into_view_container_keeps_root_still_for_panel_link() {
    let fixture = Fixture::new();
    let html = std::fs::read_to_string(&fixture.0).unwrap()
        .replace("overflow:visible;background:#336699", "overflow:auto;background:#336699")
        .replace("left:20px;top:60px;width:80px", "left:20px;top:260px;width:80px")
        .replace("<a id=subject href=#destination></a>",
            "<a id=subject href=#destination></a><div style='position:absolute;top:800px;width:1px;height:20px'></div>");
    std::fs::write(&fixture.0, html).unwrap();
    let mut app = fixture.open();
    let panel = id(&app, "box");
    let subject = id(&app, "subject");
    let top = app.content_top();
    assert_eq!(app.scroll, 0);
    assert_eq!(screen_pixel(&app.draw(), 430, top + 212), 0x336699);
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "action.onclick=function(){document.getElementById('subject').scrollIntoView({block:'start',container:'nearest'});document.title='Nearest_panel';};");
    assert_eq!(result.errors, 0, "{}", page.report());
    click_control(&mut app, "action");
    assert_eq!(app.document.title, "Nearest_panel");
    assert_eq!(app.page.nested_scrolls().get(&panel), Some(&260));
    assert_eq!(app.scroll, 0, "Nearest panel must not move the root");
    assert_eq!(app.page.link_node_at(430, 212), Some(subject));
    assert_eq!(screen_pixel(&app.draw(), 430, top + 212), 0xcc3300);
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "if(box.scrollTop!==260||root.scrollTop!==0||document.getElementById('subject').getBoundingClientRect().y-box.getBoundingClientRect().y!==0)throw 'nearest container geometry';");
    assert_eq!(result.errors, 0, "{}", page.report());
    let (action, hit) = app.primary_anchor_down(430, top + 212, false);
    assert!(matches!(action, PlatformAction::None));
    let hit = hit.expect("Nearest-revealed link must be pointer reachable");
    assert!(app.anchor_hit_valid(&hit, 430, top + 212, false, 0));
    app.pointer_cancel();
    let input = AnchorMouseInput {
        screen_x: 430.0, screen_y: f64::from(top + 212),
        ..AnchorMouseInput::default()
    };
    assert!(matches!(
        app.activate_anchor(hit, 430, top + 212, false, input).unwrap(),
        AnchorDefault::Cancelled
    ));
    assert_eq!(app.document.title, "Trusted_link");
}

#[test]
fn nearest_scroll_into_view_container_falls_back_to_root() {
    let fixture = Fixture::new();
    let mut app = fixture.open();
    let marker = id(&app, "bottom-marker");
    let rect = app.page.border_rects[marker].unwrap();
    let viewport_height = app.viewport_height();
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "action.onclick=function(){document.getElementById('bottom-marker').scrollIntoView({block:'end',container:'nearest'});document.title='Nearest_root';};");
    assert_eq!(result.errors, 0, "{}", page.report());
    click_control(&mut app, "action");
    assert_eq!(app.document.title, "Nearest_root");
    assert_eq!(app.scroll, rect.y + rect.height - viewport_height);
    assert_eq!(screen_pixel(&app.draw(), rect.x + 5,
        app.content_top() + rect.y + 5 - app.scroll), 0x228844);
}

#[test]
fn nearest_scroll_into_view_container_stops_at_inner_panel() {
    let fixture = Fixture::new();
    let html = std::fs::read_to_string(&fixture.0).unwrap()
        .replace("overflow:visible;background:#336699", "overflow:auto;background:#336699")
        .replace("left:20px;top:60px;width:80px", "left:20px;top:260px;width:80px")
        .replace("<div id=box><a id=subject href=#destination></a></div>",
            "<div id=box><div id=inner style='position:relative;left:10px;top:20px;width:140px;height:100px;overflow:auto;background:#88aa44'><a id=subject href=#destination></a><div style='position:absolute;top:800px;width:1px;height:20px'></div></div><div style='position:absolute;top:800px;width:1px;height:20px'></div></div>");
    std::fs::write(&fixture.0, html).unwrap();
    let mut app = fixture.open();
    let inner = id(&app, "inner");
    let outer = id(&app, "box");
    let top = app.content_top();
    assert!(app.page.scroll_heights[inner].unwrap() > 260);
    assert!(app.page.scroll_heights[outer].unwrap() > 180);
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "action.onclick=function(){document.getElementById('subject').scrollIntoView({block:'start',container:'nearest'});document.title='Nearest_inner';};");
    assert_eq!(result.errors, 0, "{}", page.report());
    click_control(&mut app, "action");
    assert_eq!(app.document.title, "Nearest_inner");
    assert_eq!(app.page.nested_scrolls().get(&inner), Some(&260));
    assert_eq!(app.page.nested_scrolls().get(&outer), None);
    assert_eq!(app.scroll, 0);
    assert_eq!(screen_pixel(&app.draw(), 430, top + 232), 0xcc3300);
}

#[test]
fn keyboard_focus_reveals_clipped_panel_control_actual_app() {
    let fixture = Fixture::new();
    let html = std::fs::read_to_string(&fixture.0).unwrap()
        .replace("left:400px;top:200px;width:200px", "left:400px;top:40px;width:200px")
        .replace("overflow:visible;background:#336699", "overflow:auto;background:#336699")
        .replace("<a id=subject href=#destination></a>",
            "<input id=panel_input style='position:absolute;left:20px;top:260px;width:80px;height:24px' value=panel><div style='position:absolute;top:800px;width:1px;height:20px'></div><a id=subject href=#destination></a>");
    std::fs::write(&fixture.0, html).unwrap();
    let mut app = fixture.open();
    let panel = id(&app, "box");
    let target = id(&app, "panel_input");
    assert_eq!(app.page.nested_scrolls().get(&panel), None);
    for _ in 0..5 {
        if matches!(app.focus, Focus::Control(node) if node == target) { break; }
        app.tab_focus(false);
    }
    assert!(matches!(app.focus, Focus::Control(node) if node == target));
    assert_eq!(app.scroll, 0, "Root was already able to show the panel");
    assert!(app.page.nested_scrolls().get(&panel).copied().unwrap_or(0) > 0,
        "Tab focus must reveal the clipped control through its overflow panel");
    let rect = app.page.controls.iter().find(|rect| rect.node == target).unwrap();
    let (x, page_y) = (rect.x + rect.width / 2, rect.y + rect.height / 2);
    assert_eq!(app.page.control_at(x, page_y), Some(target));
    let y = app.content_top() + page_y - app.scroll;
    assert!(y >= app.content_top() && y < app.content_bottom());
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "if(box.scrollTop<=0||document.activeElement.id!=='panel_input')throw 'focused panel geometry';");
    assert_eq!(result.errors, 0, "{}", page.report());
}

#[test]
fn keyboard_focus_reveals_horizontal_panel_input_actual_app() {
    let fixture = Fixture::new();
    let html = std::fs::read_to_string(&fixture.0).unwrap()
        .replace("left:400px;top:200px;width:200px", "left:400px;top:40px;width:200px")
        .replace("overflow:visible;background:#336699", "overflow:auto;background:#336699")
        .replace("<a id=subject href=#destination></a>",
            "<input id=panel_input style='position:absolute;left:260px;top:60px;width:80px;height:24px' value=panel><div style='position:absolute;left:500px;top:0;width:10px;height:10px'></div><a id=subject href=#destination></a>");
    std::fs::write(&fixture.0, html).unwrap();
    let mut app = fixture.open();
    let panel = id(&app, "box");
    let target = id(&app, "panel_input");
    assert_eq!(app.page.nested_scrolls_x().get(&panel), None);
    for _ in 0..5 {
        if matches!(app.focus, Focus::Control(node) if node == target) { break; }
        app.tab_focus(false);
    }
    assert!(matches!(app.focus, Focus::Control(node) if node == target));
    assert!(app.page.nested_scrolls_x().get(&panel).copied().unwrap_or(0) > 0,
        "Tab focus must reveal the input across the panel's horizontal overflow");
    assert_eq!(app.page.nested_scrolls().get(&panel), None);
    assert_eq!(app.scroll, 0);
    let rect = app.page.controls.iter().find(|rect| rect.node == target).unwrap();
    let (x, page_y) = (rect.x + rect.width / 2, rect.y + rect.height / 2);
    assert!(x >= 400 && x < 600, "Focused input must be inside panel viewport");
    assert_eq!(app.page.control_at(x, page_y), Some(target));
    let y = app.content_top() + page_y;
    assert!(y >= app.content_top() && y < app.content_bottom());
    assert_ne!(screen_pixel(&app.draw(), x, y), 0x336699,
        "The focused control must paint over the panel background");
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "if(box.scrollLeft<=0||box.scrollTop!==0||root.scrollTop!==0||document.activeElement.id!=='panel_input')throw 'horizontal focus geometry';");
    assert_eq!(result.errors, 0, "{}", page.report());
    app.paste(" reached");
    assert_eq!(app.forms.controls[&target].value.text(), "panel reached");
    clean(&app);
}

#[test]
fn keyboard_focus_chains_panel_and_root_actual_app() {
    let fixture = Fixture::new();
    let html = std::fs::read_to_string(&fixture.0).unwrap()
        .replace("left:400px;top:200px;width:200px", "left:400px;top:260px;width:200px")
        .replace("overflow:visible;background:#336699", "overflow:auto;background:#336699")
        .replace("<a id=subject href=#destination></a>",
            "<input id=panel_input style='position:absolute;left:20px;top:260px;width:80px;height:24px' value=panel><div style='position:absolute;top:800px;width:1px;height:20px'></div><a id=subject href=#destination></a>");
    std::fs::write(&fixture.0, html).unwrap();
    let mut app = fixture.open();
    let panel = id(&app, "box");
    let target = id(&app, "panel_input");
    for _ in 0..5 {
        if matches!(app.focus, Focus::Control(node) if node == target) { break; }
        app.tab_focus(false);
    }
    assert!(matches!(app.focus, Focus::Control(node) if node == target));
    let offset = app.page.nested_scrolls().get(&panel).copied().unwrap_or(0);
    assert!(offset > 0 && app.scroll > 0, "Panel and root must both reveal the focused input");
    let rect = app.page.controls.iter().find(|rect| rect.node == target).unwrap();
    let (x, page_y) = (rect.x + rect.width / 2, rect.y + rect.height / 2);
    assert_eq!(app.page.control_at(x, page_y), Some(target));
    let y = app.content_top() + page_y - app.scroll;
    assert!(y >= app.content_top() && y < app.content_bottom());
    let source = format!(
        "if(box.scrollTop!=={offset}||document.documentElement.scrollTop!=={}||document.activeElement.id!=='panel_input')throw 'keyboard panel/root readback';",
        app.scroll);
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms, &source);
    assert_eq!(result.errors, 0, "{}", page.report());
}

#[test]
fn keyboard_focus_reveals_two_panels_actual_app() {
    let fixture = Fixture::new();
    let html = std::fs::read_to_string(&fixture.0).unwrap()
        .replace("left:400px;top:200px;width:200px", "left:400px;top:40px;width:200px")
        .replace("overflow:visible;background:#336699", "overflow:auto;background:#336699")
        .replace("<div id=box><a id=subject href=#destination></a></div>",
            "<div id=box><div id=inner style='position:relative;left:10px;top:260px;width:140px;height:100px;overflow:auto;background:#88aa44'><input id=panel_input style='position:absolute;left:10px;top:260px;width:80px;height:24px' value=panel><div style='position:absolute;top:800px;width:1px;height:20px'></div></div><div style='position:absolute;top:800px;width:1px;height:20px'></div><a id=subject href=#destination></a></div>");
    std::fs::write(&fixture.0, html).unwrap();
    let mut app = fixture.open();
    let outer = id(&app, "box");
    let inner = id(&app, "inner");
    let target = id(&app, "panel_input");
    for _ in 0..5 {
        if matches!(app.focus, Focus::Control(node) if node == target) { break; }
        app.tab_focus(false);
    }
    assert!(matches!(app.focus, Focus::Control(node) if node == target));
    let inner_offset = app.page.nested_scrolls().get(&inner).copied().unwrap_or(0);
    let outer_offset = app.page.nested_scrolls().get(&outer).copied().unwrap_or(0);
    assert!(inner_offset > 0 && outer_offset > 0,
        "Tab focus must reveal through both panels: inner={inner_offset}, outer={outer_offset}");
    let rect = app.page.controls.iter().find(|rect| rect.node == target).unwrap();
    let (x, page_y) = (rect.x + rect.width / 2, rect.y + rect.height / 2);
    assert_eq!(app.page.control_at(x, page_y), Some(target), "Revealed input must be pointer reachable");
    assert_eq!(screen_pixel(&app.draw(), 415, app.content_top() + 140), 0x88aa44);
    let source = format!(
        "if(document.getElementById('inner').scrollTop!=={inner_offset}||box.scrollTop!=={outer_offset}||document.activeElement.id!=='panel_input')throw 'nested focus readback';");
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms, &source);
    assert_eq!(result.errors, 0, "{}", page.report());
}

#[test]
fn repeated_nested_clip_scroll_actual_app_timing() {
    let fixture = Fixture::new();
    let mut content = String::new();
    for index in 0..600 {
        content.push_str(&format!(
            "<a id=item{index} href=#destination style='display:block;height:8px;background:#cc3300'></a>"
        ));
    }
    for _ in 0..16 {
        content = format!("<div style='height:300px;overflow:hidden'>{content}</div>");
    }
    let html = std::fs::read_to_string(&fixture.0).unwrap()
        .replace("left:400px;top:200px;width:200px", "left:400px;top:40px;width:200px")
        .replace("overflow:visible;background:#336699", "overflow:auto;background:#336699")
        .replace("<div id=box><a id=subject href=#destination></a></div>",
            &format!("<div id=box>{content}<a id=subject href=#destination></a><div style='position:absolute;top:800px;width:1px;height:20px'></div></div>"));
    std::fs::write(&fixture.0, html).unwrap();
    let mut app = fixture.open();
    let panel = id(&app, "box");
    let target = id(&app, "item12");
    assert!(app.page.scroll_heights[panel].unwrap() > 180);
    let mut times = Vec::new();
    for _ in 0..3 {
        let start = std::time::Instant::now();
        for step in 0..100 {
            assert!(app.page.set_nested_scroll(&app.document, panel,
                if step % 2 == 0 { 40 } else { 0 }).unwrap());
        }
        times.push(start.elapsed().as_micros());
    }
    println!("nested_clip_100_us={times:?}");
    assert!(app.page.set_nested_scroll(&app.document, panel, 40).unwrap());
    let rect = app.page.visual_border_rects[target].unwrap();
    let (x, y) = ((rect.x + rect.width / 2.0).round() as i32,
        (rect.y + rect.height / 2.0).round() as i32);
    assert_eq!(app.page.link_node_at(x, y), Some(target));
    assert_eq!(screen_pixel(&app.draw(), x, app.content_top() + y), 0xcc3300);
    assert!(app.page.set_nested_scroll(&app.document, panel, 0).unwrap());
    assert_eq!(app.page.nested_scrolls().get(&panel), None);
}

#[test]
fn nested_horizontal_panel_reveals_clickable_link_in_actual_app() {
    let fixture = Fixture::new();
    let html = std::fs::read_to_string(&fixture.0).unwrap()
        .replace("overflow:visible;background:#336699", "overflow:auto;background:#336699")
        .replace("left:20px;top:60px;width:80px", "left:260px;top:60px;width:80px");
    std::fs::write(&fixture.0, html).unwrap();
    let mut app = fixture.open();
    let subject = id(&app, "subject");
    let top = app.content_top();
    assert_eq!(screen_pixel(&app.draw(), 540, top + 260), 0x336699);
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "box.scrollLeft=120;if(box.scrollLeft!==120||box.scrollTop!==0||document.getElementById('subject').getBoundingClientRect().x!==540)throw 'horizontal panel readback';");
    assert_eq!(result.errors, 0, "{}", page.report());
    assert!(app.apply_script_scroll(), "App must deliver the script's measured panel move");
    assert_eq!(app.page.link_node_at(540, 260), Some(subject));
    assert_eq!(screen_pixel(&app.draw(), 540, top + 260), 0xcc3300);
    let (action, hit) = app.primary_anchor_down(540, top + 260, false);
    assert!(matches!(action, PlatformAction::None));
    let hit = hit.expect("Horizontally revealed link must be pointer reachable");
    assert!(app.anchor_hit_valid(&hit, 540, top + 260, false, 0));
    app.pointer_cancel();
    let input = AnchorMouseInput { screen_x: 540.0, screen_y: f64::from(top + 260),
        ..AnchorMouseInput::default() };
    assert!(matches!(app.activate_anchor(hit, 540, top + 260, false, input).unwrap(),
        AnchorDefault::Cancelled));
    assert_eq!(app.document.title, "Trusted_link");
    app.resize(641, 480);
    assert_eq!(app.page.link_node_at(540, 260), Some(subject));
    assert_eq!(screen_pixel(&app.draw(), 540, app.content_top() + 260), 0xcc3300);
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "if(box.scrollLeft!==120||box.scrollTop!==0)throw 'horizontal panel state after resize';");
    assert_eq!(result.errors, 0, "{}", page.report());
}

#[test]
fn nested_horizontal_panel_shift_wheel_reveals_trusted_link() {
    let fixture = Fixture::new();
    let html = std::fs::read_to_string(&fixture.0).unwrap()
        .replace("overflow:visible;background:#336699", "overflow:auto;background:#336699")
        .replace("left:20px;top:60px;width:80px", "left:260px;top:60px;width:80px");
    std::fs::write(&fixture.0, html).unwrap();
    let mut app = fixture.open();
    let panel = id(&app, "box");
    let subject = id(&app, "subject");
    let top = app.content_top();
    assert_eq!(screen_pixel(&app.draw(), 540, top + 260), 0x336699);
    app.wheel_at(540, top + 260, -200, false, true);
    assert_eq!(app.page.nested_scrolls_x().get(&panel), Some(&120));
    assert_eq!(app.page.nested_scrolls().get(&panel), None);
    assert_eq!(app.scroll, 0);
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "if(box.scrollLeft!==120||box.scrollTop!==0||root.scrollTop!==0||document.getElementById('subject').getBoundingClientRect().x!==540)throw 'Shift wheel panel geometry';");
    assert_eq!(result.errors, 0, "{}", page.report());
    assert_eq!(app.page.link_node_at(540, 260), Some(subject));
    assert_eq!(screen_pixel(&app.draw(), 540, top + 260), 0xcc3300);
    let (action, hit) = app.primary_anchor_down(540, top + 260, false);
    assert!(matches!(action, PlatformAction::None));
    let hit = hit.expect("Shift wheel revealed link must be reachable");
    assert!(app.anchor_hit_valid(&hit, 540, top + 260, false, 0));
    app.pointer_cancel();
    let input = AnchorMouseInput { screen_x: 540.0, screen_y: f64::from(top + 260),
        ..AnchorMouseInput::default() };
    assert!(matches!(app.activate_anchor(hit, 540, top + 260, false, input).unwrap(),
        AnchorDefault::Cancelled));
    assert_eq!(app.document.title, "Trusted_link");
    app.wheel_at(540, top + 260, 200, false, true);
    assert_eq!(app.page.nested_scrolls_x().get(&panel), None);
    assert_eq!(app.scroll, 0);
    clean(&app);
}

#[test]
fn nested_horizontal_scene_moves_paint_and_hit_together() {
    let fixture = Fixture::new();
    let html = std::fs::read_to_string(&fixture.0).unwrap()
        .replace("overflow:visible;background:#336699", "overflow:auto;background:#336699")
        .replace("left:20px;top:60px;width:80px", "left:260px;top:60px;width:80px");
    std::fs::write(&fixture.0, html).unwrap();
    let mut app = fixture.open();
    let panel = id(&app, "box");
    let subject = id(&app, "subject");
    let top = app.content_top();
    assert_eq!(screen_pixel(&app.draw(), 540, top + 260), 0x336699);
    assert!(app.page.set_nested_scroll_x(&app.document, panel, 120).unwrap());
    assert_eq!(app.page.nested_scrolls_x().get(&panel), Some(&120));
    assert_eq!(app.page.link_node_at(540, 260), Some(subject));
    assert_eq!(screen_pixel(&app.draw(), 540, top + 260), 0xcc3300);
    assert!(app.page.set_nested_scroll_x(&app.document, panel, 0).unwrap());
    assert_eq!(app.page.link_node_at(540, 260), None);
    assert_eq!(screen_pixel(&app.draw(), 540, top + 260), 0x336699);
}

#[test]
fn measured_panel_scroll_to_method_reveals_trusted_app_link() {
    let fixture = Fixture::new();
    let html = std::fs::read_to_string(&fixture.0).unwrap()
        .replace("overflow:visible;background:#336699", "overflow:auto;background:#336699")
        .replace("left:20px;top:60px;width:80px", "left:260px;top:60px;width:80px");
    std::fs::write(&fixture.0, html).unwrap();
    let mut app = fixture.open();
    let panel = id(&app, "box");
    let subject = id(&app, "subject");
    let top = app.content_top();
    assert_eq!(screen_pixel(&app.draw(), 540, top + 260), 0x336699);
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "action.onclick=function(){box.scrollTo({left:120,top:0,behavior:'instant'});document.title='Method_scrolled';};");
    assert_eq!(result.errors, 0, "{}", page.report());
    click_control(&mut app, "action");
    assert_eq!(app.document.title, "Method_scrolled");
    assert_eq!(app.page.nested_scrolls_x().get(&panel), Some(&120));
    assert_eq!(app.page.nested_scrolls().get(&panel), None);
    assert_eq!(app.scroll, 0);
    assert_eq!(app.page.link_node_at(540, 260), Some(subject));
    assert_eq!(screen_pixel(&app.draw(), 540, top + 260), 0xcc3300);
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "if(box.scrollLeft!==120||box.scrollTop!==0||root.scrollTop!==0)throw 'method offset readback';");
    assert_eq!(result.errors, 0, "{}", page.report());
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "box.scrollBy({left:-20,top:0,behavior:'instant'});if(box.scrollLeft!==100)throw 'relative options';box.scrollBy(20,0);if(box.scrollLeft!==120)throw 'relative numbers';box.scrollTo(120,0);if(box.scrollLeft!==120)throw 'absolute numbers';var blocked=false;try{box.scrollTo({left:0,behavior:'smooth'});}catch(e){blocked=true;}if(!blocked||box.scrollLeft!==120)throw 'smooth guard';");
    assert_eq!(result.errors, 0, "{}", page.report());
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "root.scrollTo({left:5,top:0});");
    assert_eq!(result.errors, 0, "Measured narrow root clamps horizontal request");
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "if(root.scrollTop!==0||box.scrollLeft!==120)throw 'root guard must preserve offsets';");
    assert_eq!(result.errors, 0, "{}", page.report());
    app.apply_script_scroll();
    assert_eq!(app.page.nested_scrolls_x().get(&panel), Some(&120));
    let (action, hit) = app.primary_anchor_down(540, top + 260, false);
    assert!(matches!(action, PlatformAction::None));
    let hit = hit.expect("Method-scrolled link must be pointer reachable");
    assert!(app.anchor_hit_valid(&hit, 540, top + 260, false, 0));
    app.pointer_cancel();
    let input = AnchorMouseInput { screen_x: 540.0, screen_y: f64::from(top + 260),
        ..AnchorMouseInput::default() };
    assert!(matches!(app.activate_anchor(hit, 540, top + 260, false, input).unwrap(),
        AnchorDefault::Cancelled));
    assert_eq!(app.document.title, "Trusted_link");
}

#[test]
fn window_scroll_to_actual_app_reveals_trusted_viewport_link() {
    let fixture = Fixture::new();
    let html = std::fs::read_to_string(&fixture.0).unwrap()
        .replace("body{height:1000px}", "body{height:1600px}")
        .replace("<div id=bottom-marker></div>", "<a id=bottom-marker href=#destination></a>");
    std::fs::write(&fixture.0, html).unwrap();
    let mut app = fixture.open();
    let marker = id(&app, "bottom-marker");
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "document.getElementById('bottom-marker').onclick=function(e){if(!e.isTrusted)throw 'trusted viewport link required';e.preventDefault();document.title='Trusted_window_link';};action.onclick=function(){window.scrollTo({top:700,behavior:'instant'});document.title='Window_revealed';};");
    assert_eq!(result.errors, 0, "{}", page.report());
    assert_eq!(app.scroll, 0);
    click_control(&mut app, "action");
    assert_eq!(app.document.title, "Window_revealed");
    assert_eq!(app.scroll, 700);
    let rect = app.page.border_rects[marker].unwrap();
    let x = rect.x + 5;
    let y = app.content_top() + rect.y - app.scroll + 5;
    assert!(y >= app.content_top() && y < app.content_bottom());
    assert_eq!(screen_pixel(&app.draw(), x, y), 0x228844);
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "if(root.scrollTop!==700)throw 'Window scroll readback';");
    assert_eq!(result.errors, 0, "{}", page.report());
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "window.scrollBy({top:-20,behavior:'instant'});if(root.scrollTop!==680)throw 'Window relative options';window.scrollBy(0,20);if(root.scrollTop!==700)throw 'Window relative numbers';window.scrollTo(0,700);if(root.scrollTop!==700)throw 'Window absolute numbers';var blocked=false;try{window.scrollTo({top:0,behavior:'bogus'});}catch(e){blocked=true;}if(!blocked||root.scrollTop!==700)throw 'Window invalid behavior guard';");
    assert_eq!(result.errors, 0, "{}", page.report());
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "window.scrollTo({left:5,top:700});");
    assert_eq!(result.errors, 0, "Measured narrow viewport clamps horizontal movement");
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "if(root.scrollTop!==700)throw 'Window horizontal guard must preserve Y';");
    assert_eq!(result.errors, 0, "{}", page.report());
    assert_eq!(app.scroll, 700);
    let (action, hit) = app.primary_anchor_down(x, y, false);
    assert!(matches!(action, PlatformAction::None));
    let hit = hit.expect("Window-revealed link must be pointer reachable");
    assert!(app.anchor_hit_valid(&hit, x, y, false, 0));
    app.pointer_cancel();
    let input = AnchorMouseInput { screen_x: f64::from(x), screen_y: f64::from(y),
        ..AnchorMouseInput::default() };
    assert!(matches!(app.activate_anchor(hit, x, y, false, input).unwrap(),
        AnchorDefault::Cancelled));
    assert_eq!(app.document.title, "Trusted_window_link");
}

#[test]
fn smooth_window_horizontal_scroll_keeps_app_paint_and_hit_aligned() {
    let fixture = Fixture::new();
    let html = std::fs::read_to_string(&fixture.0).unwrap()
        .replace("body{height:1000px}", "body{height:1000px;width:1600px}")
        .replace("left:420px;top:900px", "left:900px;top:200px")
        .replace("<div id=bottom-marker></div>", "<a id=bottom-marker href=#destination></a>");
    std::fs::write(&fixture.0, html).unwrap();
    let mut app = fixture.open();
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "action.onclick=function(e){if(!e.isTrusted)throw 'trusted navigation required';window.scrollTo({left:600,behavior:'smooth'});document.title='Window_horizontal_started';};");
    assert_eq!(result.errors, 0, "{}", page.report());
    click_control(&mut app, "action");
    assert_eq!(app.document.title, "Window_horizontal_started");
    assert_eq!(app.scroll_x, 0);
    assert!(app.next_page_timer().is_some());
    std::thread::sleep(std::time::Duration::from_millis(40));
    assert!(app.poll_page_timer());
    assert!(app.scroll_x > 0 && app.scroll_x < 600);
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(app.poll_page_timer());
    assert_eq!(app.scroll_x, 600);
    let marker = id(&app, "bottom-marker");
    let rect = app.page.border_rects[marker].unwrap();
    let (x, y) = (rect.x - app.scroll_x + 5, app.content_top() + rect.y + 5);
    assert_eq!(screen_pixel(&app.draw(), x, y), 0x228844);
    assert!(app.anchor_hit(x, y, 0).is_some());
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "if(window.scrollX!==600||root.scrollLeft!==600)throw 'horizontal final CSSOM offset';window.scrollBy({left:-200,behavior:'smooth'});");
    assert_eq!(result.errors, 0, "{}", page.report());
    assert!(app.apply_script_scroll());
    std::thread::sleep(std::time::Duration::from_millis(320));
    assert!(app.poll_page_timer());
    assert_eq!(app.scroll_x, 400);
}

#[test]
fn smooth_window_scroll_actual_app_navigation_and_interruption() {
    let fixture = Fixture::new();
    let html = std::fs::read_to_string(&fixture.0).unwrap()
        .replace("body{height:1000px}", "body{height:1600px}")
        .replace("<div id=bottom-marker></div>", "<a id=bottom-marker href=#destination></a>");
    std::fs::write(&fixture.0, html).unwrap();
    let mut app = fixture.open();
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "action.onclick=function(e){if(!e.isTrusted)throw 'trusted navigation required';window.scrollTo({top:700,behavior:'smooth'});document.title='Window_smooth_started';};");
    assert_eq!(result.errors, 0, "{}", page.report());
    click_control(&mut app, "action");
    assert_eq!(app.document.title, "Window_smooth_started");
    assert_eq!(app.scroll, 0);
    assert!(app.next_page_timer().is_some());
    std::thread::sleep(std::time::Duration::from_millis(40));
    assert!(app.poll_page_timer());
    assert!(app.scroll > 0 && app.scroll < 700);
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(app.poll_page_timer());
    assert_eq!(app.scroll, 700);
    let marker = id(&app, "bottom-marker");
    let rect = app.page.border_rects[marker].unwrap();
    let (x, y) = (rect.x + 5, app.content_top() + rect.y - app.scroll + 5);
    assert_eq!(screen_pixel(&app.draw(), x, y), 0x228844);
    assert!(app.anchor_hit(x, y, 0).is_some());
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "window.scrollBy({top:-300,behavior:'smooth'});if(window.scrollY!==700)throw 'relative movement must be pending';");
    assert_eq!(result.errors, 0, "{}", page.report());
    assert!(app.apply_script_scroll());
    assert_eq!(app.scroll, 700);
    std::thread::sleep(std::time::Duration::from_millis(40));
    assert!(app.poll_page_timer());
    assert!(app.scroll > 400 && app.scroll < 700);
    app.wheel(-120, false);
    assert!(app.next_page_timer().is_none());
    let stopped = app.scroll;
    std::thread::sleep(std::time::Duration::from_millis(320));
    assert!(!app.poll_page_timer());
    assert_eq!(app.scroll, stopped);
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "window.scrollTo({top:700,behavior:'instant'});");
    assert_eq!(result.errors, 0, "{}", page.report());
    assert!(app.apply_script_scroll());
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "window.scrollBy({top:-300,behavior:'smooth'});");
    assert_eq!(result.errors, 0, "{}", page.report());
    assert!(app.apply_script_scroll());
    std::thread::sleep(std::time::Duration::from_millis(320));
    assert!(app.poll_page_timer());
    assert_eq!(app.scroll, 400);
    assert!(app.next_page_timer().is_none());
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "if(window.scrollY!==400||root.scrollTop!==400)throw 'relative final CSSOM offset';");
    assert_eq!(result.errors, 0, "{}", page.report());
}

#[test]
fn smooth_scroll_into_view_actual_app_trusted_navigation_progresses() {
    let fixture = Fixture::new();
    let html = std::fs::read_to_string(&fixture.0).unwrap()
        .replace("body{height:1000px}", "body{height:1600px}")
        .replace("<div id=bottom-marker></div>", "<a id=bottom-marker href=#destination></a>");
    std::fs::write(&fixture.0, html).unwrap();
    let mut app = fixture.open();
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "action.onclick=function(e){if(!e.isTrusted)throw 'trusted navigation required';document.getElementById('bottom-marker').scrollIntoView({behavior:'smooth',block:'start'});document.title='Smooth_started';};");
    assert_eq!(result.errors, 0, "{}", page.report());
    click_control(&mut app, "action");
    assert_eq!(app.document.title, "Smooth_started");
    assert_eq!(app.scroll, 0);
    assert!(app.next_page_timer().is_some());
    app.reflow();
    assert!(app.next_page_timer().is_some(), "Unrelated reflow must preserve smooth navigation");
    std::thread::sleep(std::time::Duration::from_millis(40));
    assert!(app.poll_page_timer());
    assert!(app.scroll > 0 && app.scroll < 900, "intermediate root position: {}", app.scroll);
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "if(root.scrollTop<=0||root.scrollTop>=900)throw 'intermediate CSSOM offset';");
    assert_eq!(result.errors, 0, "{}", page.report());
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(app.poll_page_timer());
    assert_eq!(app.scroll, 900);
    assert!(app.next_page_timer().is_none());
    let marker = id(&app, "bottom-marker");
    let rect = app.page.border_rects[marker].unwrap();
    let (x, y) = (rect.x + 5, app.content_top() + rect.y - app.scroll + 5);
    assert_eq!(screen_pixel(&app.draw(), x, y), 0x228844);
    assert!(app.anchor_hit(x, y, 0).is_some());
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "window.scrollTo({top:0,behavior:'instant'});");
    assert_eq!(result.errors, 0, "{}", page.report());
    assert!(app.apply_script_scroll());
    assert_eq!(app.scroll, 0);
    click_control(&mut app, "action");
    std::thread::sleep(std::time::Duration::from_millis(40));
    assert!(app.poll_page_timer());
    let before_wheel = app.scroll;
    app.wheel(-120, false);
    assert!(app.scroll > before_wheel);
    assert!(app.next_page_timer().is_none());
    let stopped = app.scroll;
    std::thread::sleep(std::time::Duration::from_millis(320));
    assert!(!app.poll_page_timer());
    assert_eq!(app.scroll, stopped);
    for stop in ["root.scrollTop=root.scrollTop;", "window.scrollTo({top:window.scrollY,behavior:'instant'});"] {
        let page = app.scripting.as_mut().unwrap();
        let result = page.console_eval(&mut app.document, &mut app.forms,
            "window.scrollTo({top:0,behavior:'instant'});");
        assert_eq!(result.errors, 0, "{}", page.report());
        assert!(app.apply_script_scroll());
        click_control(&mut app, "action");
        std::thread::sleep(std::time::Duration::from_millis(40));
        assert!(app.poll_page_timer());
        let stopped = app.scroll;
        let page = app.scripting.as_mut().unwrap();
        let result = page.console_eval(&mut app.document, &mut app.forms, stop);
        assert_eq!(result.errors, 0, "{}", page.report());
        assert!(app.apply_script_scroll(), "Explicit instant write must stop the animation");
        assert_eq!(app.scroll, stopped);
        assert!(app.next_page_timer().is_none());
    }
}

#[test]
fn window_viewport_readbacks_actual_app_scroll_progress_and_trusted_link() {
    let fixture = Fixture::new();
    let html = std::fs::read_to_string(&fixture.0).unwrap()
        .replace("body{height:1000px}", "body{height:1600px}")
        .replace("<div id=bottom-marker></div>", "<a id=bottom-marker href=#destination></a>");
    std::fs::write(&fixture.0, html).unwrap();
    let mut app = fixture.open();
    let marker = id(&app, "bottom-marker");
    let expected_height = app.viewport_height();
    // The width of the window includes its scroll bar.
    let expected_width = app.width;
    let source = format!(r#"
var marker=document.getElementById('bottom-marker');
marker.onclick=function(e){{if(!e.isTrusted)throw 'trusted viewport link required';e.preventDefault();document.title='Trusted_window_progress_link';}};
action.onclick=function(){{
 if(window.innerWidth!=={expected_width}||window.innerHeight!=={expected_height}||window.scrollY!==0||window.pageYOffset!==0||window.scrollX!==0||window.pageXOffset!==0||scrollY!==0||pageYOffset!==0||innerWidth!=={expected_width}||innerHeight!=={expected_height})throw 'initial Window viewport geometry';
 window.scrollTo(0,700);
 if(window.scrollY!==700||window.pageYOffset!==700||root.scrollTop!==700||scrollY!==700||pageYOffset!==700)throw 'live Window scroll progress';
 document.title='Window_progress_revealed';
}};
"#);
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms, &source);
    assert_eq!(result.errors, 0, "{}", page.report());
    assert_eq!(app.scroll, 0);
    click_control(&mut app, "action");
    assert_eq!(app.document.title, "Window_progress_revealed");
    assert_eq!(app.scroll, 700);
    let rect = app.page.border_rects[marker].unwrap();
    let x = rect.x + 5;
    let y = app.content_top() + rect.y - app.scroll + 5;
    assert!(y >= app.content_top() && y < app.content_bottom());
    assert_eq!(screen_pixel(&app.draw(), x, y), 0x228844);
    let (action, hit) = app.primary_anchor_down(x, y, false);
    assert!(matches!(action, PlatformAction::None));
    let hit = hit.expect("Window progress revealed link must be pointer reachable");
    assert!(app.anchor_hit_valid(&hit, x, y, false, 0));
    app.pointer_cancel();
    let input = AnchorMouseInput { screen_x: f64::from(x), screen_y: f64::from(y),
        ..AnchorMouseInput::default() };
    assert!(matches!(app.activate_anchor(hit, x, y, false, input).unwrap(),
        AnchorDefault::Cancelled));
    assert_eq!(app.document.title, "Trusted_window_progress_link");
}

#[test]
fn scroll_margin_fixed_header_app_reveals_section_link_below_header() {
    let fixture = Fixture::new();
    let html = std::fs::read_to_string(&fixture.0).unwrap()
        .replace("body{height:1000px}", "body{height:1600px}")
        .replace("#action{display:block;position:fixed;left:220px;top:20px", "#action{display:block;position:fixed;left:220px;top:100px")
        .replace("</style>", "#bottom-marker{scroll-margin-top:80px}</style>")
        .replace("<div id=bottom-marker></div>", "<a id=bottom-marker href=#destination></a>")
        .replace("</body>", "<div id=fixed-header style='position:fixed;left:0;top:0;width:628px;height:80px;background:#335577'></div></body>");
    std::fs::write(&fixture.0, html).unwrap();
    let mut app = fixture.open();
    let marker = id(&app, "bottom-marker");
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "document.getElementById('bottom-marker').onclick=function(e){if(!e.isTrusted)throw 'trusted section link required';e.preventDefault();document.title='Trusted_margin_link';};action.onclick=function(){document.getElementById('bottom-marker').scrollIntoView({block:'start'});document.title='Margin_revealed';};");
    assert_eq!(result.errors, 0, "{}", page.report());
    assert_eq!(app.scroll, 0);
    click_control(&mut app, "action");
    assert_eq!(app.document.title, "Margin_revealed");
    assert_eq!(app.scroll, 820, "80px scroll margin keeps the 900px section below the fixed header");
    let rect = app.page.border_rects[marker].unwrap();
    let x = rect.x + 5;
    let y = app.content_top() + rect.y - app.scroll + 5;
    assert_eq!(y, app.content_top() + 85);
    assert_eq!(screen_pixel(&app.draw(), 450, app.content_top() + 40), 0x335577);
    assert_eq!(screen_pixel(&app.draw(), x, y), 0x228844);
    let (action, hit) = app.primary_anchor_down(x, y, false);
    assert!(matches!(action, PlatformAction::None));
    let hit = hit.expect("Section link below fixed header must be pointer reachable");
    assert!(app.anchor_hit_valid(&hit, x, y, false, 0));
    app.pointer_cancel();
    let input = AnchorMouseInput { screen_x: f64::from(x), screen_y: f64::from(y),
        ..AnchorMouseInput::default() };
    assert!(matches!(app.activate_anchor(hit, x, y, false, input).unwrap(),
        AnchorDefault::Cancelled));
    assert_eq!(app.document.title, "Trusted_margin_link");
}

#[test]
fn root_horizontal_scroll_into_view_reveals_and_activates_offscreen_link() {
    let fixture = Fixture::new();
    let html = std::fs::read_to_string(&fixture.0).unwrap()
        .replace("body{height:1000px}", "body{height:1000px;width:1600px}")
        .replace("left:420px;top:900px", "left:900px;top:200px")
        .replace("<div id=bottom-marker></div>", "<a id=bottom-marker href=#destination></a>");
    std::fs::write(&fixture.0, html).unwrap();
    let mut app = fixture.open();
    let marker = id(&app, "bottom-marker");
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "document.getElementById('bottom-marker').onclick=function(e){if(!e.isTrusted)throw 'trusted link required';e.preventDefault();document.title='Trusted_root_horizontal';};action.onclick=function(){document.getElementById('bottom-marker').scrollIntoView({inline:'start',block:'nearest'});document.title='Root_horizontal_revealed';};");
    assert_eq!(result.errors, 0, "{}", page.report());
    click_control(&mut app, "action");
    assert_eq!(app.document.title, "Root_horizontal_revealed");
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "if(root.scrollLeft!==900||window.scrollX!==900)throw 'root horizontal readback';");
    assert_eq!(result.errors, 0, "{}", page.report());
    let x = 5;
    let y = app.content_top() + 205;
    assert_eq!(screen_pixel(&app.draw(), x, y), 0x228844);
    let (action, hit) = app.primary_anchor_down(x, y, false);
    assert!(matches!(action, PlatformAction::None));
    let hit = hit.expect("Root horizontally revealed link must be pointer reachable");
    assert!(app.anchor_hit_valid(&hit, x, y, false, 0));
    app.pointer_cancel();
    let input = AnchorMouseInput { screen_x: f64::from(x), screen_y: f64::from(y),
        ..AnchorMouseInput::default() };
    assert!(matches!(app.activate_anchor(hit, x, y, false, input).unwrap(),
        AnchorDefault::Cancelled));
    assert_eq!(app.document.title, "Trusted_root_horizontal");
    assert_eq!(app.page.link_node_at(5, 205), Some(marker));
    assert_eq!(app.page.control_at(225, 25), Some(id(&app, "action")), "fixed action keeps its horizontal position");
    app.wheel_with_target(-120, false, Some((x, y)), true);
    assert_eq!(app.scroll_x, 972, "horizontal wheel reaches measured root limit");
    app.wheel_with_target(120, false, Some((x, y)), true);
    assert_eq!(app.scroll_x, 900);
    assert_eq!(app.page.link_node_at(5, 205), Some(marker));
    app.reflow();
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "if(window.scrollX!==900||document.getElementById('bottom-marker').getBoundingClientRect().x!==0)throw 'reflowed root geometry';");
    assert_eq!(result.errors, 0, "{}", page.report());
    assert_eq!(screen_pixel(&app.draw(), 5, y), 0x228844);
    assert_eq!(app.page.link_node_at(5, 205), Some(marker));
}

#[cfg(chezcat_probes)]
#[test]
fn root_horizontal_dense_wheel_probe() {
    let fixture = Fixture::new();
    let mut rows = String::new();
    for index in 0..1200 {
        rows.push_str(&format!("<a id=row{index} href=#destination style='display:block;position:absolute;left:900px;top:{}px;width:220px;height:18px;background:#228844'>row {index}</a>", 180 + index * 22));
    }
    let html = std::fs::read_to_string(&fixture.0).unwrap()
        .replace("body{height:1000px}", "body{height:28000px;width:1600px}")
        .replace("</body>", &format!("{rows}</body>"));
    std::fs::write(&fixture.0, html).unwrap();
    let mut app = fixture.open();
    assert!(app.document.nodes.len() > 1200, "hits={}", app.document.nodes.len());
    app.set_scroll_x(900);
    let marker = id(&app, "row1");
    assert_eq!(app.page.link_node_at(5, 205), Some(marker));
    assert_eq!(screen_pixel(&app.draw(), 5, app.content_top() + 205), 0x228844);
    let mut samples = Vec::new();
    for _ in 0..5 {
        let start = std::time::Instant::now();
        for step in 0..100 {
            app.wheel_with_target(if step % 2 == 0 { -120 } else { 120 }, false, None, true);
        }
        samples.push(start.elapsed().as_micros());
        assert_eq!(app.scroll_x, 900);
        assert_eq!(app.page.link_node_at(5, 205), Some(marker));
    }
    let x = 5;
    let y = app.content_top() + 205;
    let (action, hit) = app.primary_anchor_down(x, y, false);
    assert!(matches!(action, PlatformAction::None));
    let hit = hit.expect("Dense-page revealed link must be pointer reachable");
    assert!(app.anchor_hit_valid(&hit, x, y, false, 0));
    app.pointer_cancel();
    assert_eq!(app.page.control_at(225, 25), Some(id(&app, "action")),
        "fixed control stays in place through horizontal wheel steps");
    println!("dense_root_horizontal_wheel_100_us={samples:?} nodes={}", app.document.nodes.len());
}

#[test]
fn root_horizontal_scroll_keeps_revealed_nested_wheel_target() {
    let fixture = Fixture::new();
    let html = std::fs::read_to_string(&fixture.0).unwrap()
        .replace("body{height:1000px}", "body{height:1000px;width:1600px}")
        .replace("</body>", "<div id=panel style='position:absolute;left:900px;top:300px;width:100px;height:40px;overflow:auto'><a id=panel-link style='display:block;width:300px;height:30px' href=#destination>Panel link</a></div></body>");
    std::fs::write(&fixture.0, html).unwrap();
    let mut app = fixture.open();
    let panel = id(&app, "panel");
    let link = id(&app, "panel-link");
    app.set_scroll_x(900);
    assert_eq!(app.page.link_node_at(5, 305), Some(link));
    app.wheel_with_target(-120, false, Some((5, app.content_top() + 305)), true);
    assert_eq!(app.page.nested_scrolls_x().get(&panel), Some(&72));
    assert_eq!(app.scroll_x, 900, "nested wheel motion must not move the root");
    assert_eq!(app.page.link_node_at(5, 305), Some(link));
}

#[test]
fn scroll_padding_fixed_header_app_reveals_section_link_below_header() {
    let fixture = Fixture::new();
    let html = std::fs::read_to_string(&fixture.0).unwrap()
        .replace("body{height:1000px}", "body{height:1600px}")
        .replace("#action{display:block;position:fixed;left:220px;top:20px", "#action{display:block;position:fixed;left:220px;top:100px")
        .replace("</style>", "html{scroll-padding-top:80px}</style>")
        .replace("<div id=bottom-marker></div>", "<a id=bottom-marker href=#destination></a>")
        .replace("</body>", "<div id=fixed-header style='position:fixed;left:0;top:0;width:628px;height:80px;background:#335577'></div></body>");
    std::fs::write(&fixture.0, html).unwrap();
    let mut app = fixture.open();
    let marker = id(&app, "bottom-marker");
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "document.getElementById('bottom-marker').onclick=function(e){if(!e.isTrusted)throw 'trusted section link required';e.preventDefault();document.title='Trusted_padding_link';};action.onclick=function(){document.getElementById('bottom-marker').scrollIntoView({block:'start'});document.title='Padding_revealed';};");
    assert_eq!(result.errors, 0, "{}", page.report());
    assert_eq!(app.scroll, 0);
    click_control(&mut app, "action");
    assert_eq!(app.document.title, "Padding_revealed");
    assert_eq!(app.scroll, 820, "80px scroll padding keeps the 900px section below the fixed header");
    let rect = app.page.border_rects[marker].unwrap();
    let x = rect.x + 5;
    let y = app.content_top() + rect.y - app.scroll + 5;
    assert_eq!(y, app.content_top() + 85);
    assert_eq!(screen_pixel(&app.draw(), 450, app.content_top() + 40), 0x335577);
    assert_eq!(screen_pixel(&app.draw(), x, y), 0x228844);
    let (action, hit) = app.primary_anchor_down(x, y, false);
    assert!(matches!(action, PlatformAction::None));
    let hit = hit.expect("Section link below fixed header must be pointer reachable");
    assert!(app.anchor_hit_valid(&hit, x, y, false, 0));
    app.pointer_cancel();
    let input = AnchorMouseInput { screen_x: f64::from(x), screen_y: f64::from(y),
        ..AnchorMouseInput::default() };
    assert!(matches!(app.activate_anchor(hit, x, y, false, input).unwrap(),
        AnchorDefault::Cancelled));
    assert_eq!(app.document.title, "Trusted_padding_link");
}

#[test]
fn scroll_padding_mixed_sign_calc_aligns_app_link_at_actual_viewport_height() {
    let fixture = Fixture::new();
    let html = std::fs::read_to_string(&fixture.0).unwrap()
        .replace("body{height:1000px}", "body{height:1600px}")
        .replace("#action{display:block;position:fixed;left:220px;top:20px", "#action{display:block;position:fixed;left:220px;top:100px")
        .replace("</style>", "html{scroll-padding-top:calc(10% - 20px)}</style>")
        .replace("<div id=bottom-marker></div>", "<a id=bottom-marker href=#destination></a>");
    std::fs::write(&fixture.0, html).unwrap();
    let mut app = fixture.open();
    let marker = id(&app, "bottom-marker");
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "action.onclick=function(){document.getElementById('bottom-marker').scrollIntoView({block:'start'});document.title='Calculated_padding';};");
    assert_eq!(result.errors, 0, "{}", page.report());
    click_control(&mut app, "action");
    assert_eq!(app.document.title, "Calculated_padding");
    let inset = (f64::from(app.viewport_height()) * 0.1 - 20.0).round() as i32;
    assert_eq!(inset, 16, "The used inset resolves against the App content scrollport");
    assert_eq!(app.scroll, 900 - inset);
    let rect = app.page.border_rects[marker].unwrap();
    let x = rect.x + 5;
    let y = app.content_top() + rect.y - app.scroll + 5;
    assert_eq!(y, app.content_top() + inset + 5);
    assert_eq!(screen_pixel(&app.draw(), x, y), 0x228844);
    assert_eq!(app.page.link_node_at(x, y - app.content_top() + app.scroll), Some(marker));
}

#[test]
fn scroll_padding_nested_panel_aligns_link_inside_padded_scrollport() {
    let fixture = Fixture::new();
    let html = std::fs::read_to_string(&fixture.0).unwrap()
        .replace("overflow:visible;background:#336699", "overflow:auto;scroll-padding-top:30px;background:#336699")
        .replace("left:20px;top:60px;width:80px", "left:20px;top:260px;width:80px")
        .replace("<a id=subject href=#destination></a>",
            "<a id=subject href=#destination></a><div style='position:absolute;top:800px;width:1px;height:20px'></div>");
    std::fs::write(&fixture.0, html).unwrap();
    let mut app = fixture.open();
    let panel = id(&app, "box");
    let subject = id(&app, "subject");
    let top = app.content_top();
    assert_eq!(app.scroll, 0);
    assert_eq!(screen_pixel(&app.draw(), 430, top + 242), 0x336699);
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "action.onclick=function(){document.getElementById('subject').scrollIntoView({block:'start',container:'nearest'});document.title='Padded_panel';};");
    assert_eq!(result.errors, 0, "{}", page.report());
    click_control(&mut app, "action");
    assert_eq!(app.document.title, "Padded_panel");
    assert_eq!(app.page.nested_scrolls().get(&panel), Some(&230));
    assert_eq!(app.scroll, 0, "Nearest panel must not move the root");
    assert_eq!(app.page.link_node_at(430, 242), Some(subject));
    assert_eq!(screen_pixel(&app.draw(), 430, top + 242), 0xcc3300);
    let page = app.scripting.as_mut().unwrap();
    let result = page.console_eval(&mut app.document, &mut app.forms,
        "if(box.scrollTop!==230||root.scrollTop!==0||document.getElementById('subject').getBoundingClientRect().y-box.getBoundingClientRect().y!==30)throw 'nearest container geometry';");
    assert_eq!(result.errors, 0, "{}", page.report());
    let (action, hit) = app.primary_anchor_down(430, top + 242, false);
    assert!(matches!(action, PlatformAction::None));
    let hit = hit.expect("Nearest-revealed link must be pointer reachable");
    assert!(app.anchor_hit_valid(&hit, 430, top + 242, false, 0));
    app.pointer_cancel();
    let input = AnchorMouseInput {
        screen_x: 430.0, screen_y: f64::from(top + 242),
        ..AnchorMouseInput::default()
    };
    assert!(matches!(
        app.activate_anchor(hit, 430, top + 242, false, input).unwrap(),
        AnchorDefault::Cancelled
    ));
    assert_eq!(app.document.title, "Trusted_link");
}
