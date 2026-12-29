//! Geometry reads use actual loaded CSS, browser viewport and live form state.
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "chezcat-geometry-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn open(&self, markup: &str) -> App {
        self.open_with_limits(markup,crate::script_geometry::Limits::default())
    }
    fn open_with_limits(&self, markup: &str,limits:crate::script_geometry::Limits) -> App {
        let path = self.0.join("page.html");
        std::fs::write(&path, markup).unwrap();
        let mut app = App::new();
        app.geometry_limits=limits;
        app.open(&path);
        assert!(!app.failed, "{}", app.status);
        app
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn id(app: &App, value: &str) -> usize {
    app.document
        .nodes
        .iter()
        .enumerate()
        .find_map(|(node, _)| (app.document.attr(node, "id") == Some(value)).then_some(node))
        .unwrap()
}
fn report(app: &App) -> String {
    app.scripting.as_ref().unwrap().report()
}

#[test]
fn nested_inline_custom_elements_expose_final_child_bounds_to_visibility_scripts() {
    let fixture = Fixture::new();
    let app = fixture.open(r#"<!doctype html><style>body{margin:0}</style>
<yt-formatted-string id=label><span>Visible result</span></yt-formatted-string>
<yt-image id=picture><img width=40 height=20 alt="preview"></yt-image>
<script>
var label=document.getElementById('label').getBoundingClientRect();
var picture=document.getElementById('picture').getBoundingClientRect();
if(label.width<=0||label.height<=0||picture.width<40||picture.height!==label.height)throw 'nested inline bounds';
// The height is that of the font. The picture reaches beyond it.
if(document.querySelector('#picture img').getBoundingClientRect().height!==20)throw 'picture bounds';
document.title='nested-inline-bounds-ok';
</script>"#);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", report(&app));
    assert_eq!(app.document.title, "nested-inline-bounds-ok");
    for name in ["label", "picture"] {
        let node = id(&app, name);
        // Separate visual bounds exist only on pages with a transform.
        assert!(app.page.visual_border_rects.is_empty() && app.page.visual_unavailable.is_empty());
        assert!(app.page.border_rects[node].unwrap().width > 0, "{name} bounds");
    }
}

#[test]
fn measured_scroll_height_uses_real_body_padding_overflow_hidden_root_and_live_mutation(){
    let fixture=Fixture::new();let app=fixture.open(r#"<html><head><style>body{margin:0}#box{height:40px;padding-bottom:50px;overflow:hidden}#child{height:150px}</style></head><body><div id=box><div id=child></div></div><div id=hidden style='display:none;height:900px'></div><script>
var box=document.getElementById('box'),child=document.getElementById('child'),viewport=document.documentElement.clientHeight;
if(box.scrollHeight!==200||document.body.scrollHeight!==90||document.documentElement.scrollHeight!==viewport)throw 'actual scrolling areas';
child.style.height='30px';if(box.scrollHeight!==90||document.body.scrollHeight!==90)throw 'same job invalidation';
child.style.height='300px';if(box.scrollHeight!==350||document.body.scrollHeight!==90)throw 'hidden receiver overflow';box.scrollHeight=1;if(box.scrollHeight!==350)throw 'readonly';
if(document.createElement('div').scrollHeight!==0||document.getElementById('hidden').scrollHeight!==0)throw 'no box';
document.documentElement.style.display='none';if(document.documentElement.scrollHeight!==viewport||document.body.scrollHeight!==0)throw 'root before no box';
document.documentElement.style.display='block';if(box.scrollHeight!==350||document.body.scrollHeight!==90)throw 'restored actual layout';document.title='measured-scroll-ok';
</script></body></html>"#);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",report(&app));assert_eq!(app.document.title,"measured-scroll-ok");
    let app=fixture.open("<html><body style='margin:17px;border:3px solid black;padding:5px;height:40px'><div style='height:20px'></div><script>if(document.body.scrollHeight!==50)throw 'body own margins and borders';</script></body></html>");assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",report(&app));
    let app=fixture.open("<html><body><div id=reverse style='display:flex;flex-direction:column-reverse;height:40px'><div style='height:100px;flex:none'></div></div><script>document.title='reverse '+document.getElementById('reverse').scrollHeight;</script></body></html>");assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",report(&app));assert_eq!(app.document.title,"reverse 100");
    for (root,body) in [("height:40px;overflow:hidden","margin:0;height:40px"),("","margin:0;height:40px;overflow:hidden")] {
        let app=fixture.open(&format!("<html style='{root}'><body style='{body}'><div style='height:300px'></div><script>if(document.body.scrollHeight!==300)throw 'actual body area';document.documentElement.scrollHeight;document.title='unmeasured viewport';</script></body></html>"));assert_eq!(app.scripting.as_ref().unwrap().error_count(),1,"{}",report(&app));assert!(report(&app).contains("unsupported viewport overflow propagation"));assert_ne!(app.document.title,"unmeasured viewport");
    }
}

#[test]
fn measured_scroll_height_zoom_scroll_resize_and_small_profile_recover(){
    let fixture=Fixture::new();let mut app=fixture.open(r#"<html><head><style>body{margin:0}#box{height:2000px}</style></head><body><div id=box></div><script>function measureScroll(){document.title=document.body.scrollHeight+','+document.documentElement.scrollHeight;}</script></body></html>"#);
    for zoom in [1.0,1.25,2.0] {
        app.set_zoom(zoom);app.set_scroll(123);
        let page=app.scripting.as_mut().unwrap();let out=page.console_eval(&mut app.document,&mut app.forms,"measureScroll();");assert_eq!(out.errors,0,"{}",report(&app));assert_eq!(app.document.title,"2000,2000");
    }
    app.show_resources();app.resize(812,600);app.set_zoom(1.5);
    let page=app.scripting.as_mut().unwrap();let out=page.console_eval(&mut app.document,&mut app.forms,"measureScroll();");assert_eq!(out.errors,0,"{}",report(&app));assert_eq!(app.document.title,"2000,2000");
    let mut app=fixture.open_with_limits(r#"<html><body><div id=box style='height:10px'></div><script>var box=document.getElementById('box');setTimeout(function(){document.title='Recovered '+box.scrollHeight;},0);for(var i=0;i<5;i++){box.style.height=(10+i)+'px';box.scrollHeight;}</script></body></html>"#,crate::script_geometry::Limits {layouts_per_job:4});
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),1,"{}",report(&app));assert!(report(&app).contains("DOM geometry layout limit"));assert!(app.poll_script_timer());assert_eq!(app.document.title,"Recovered 14");
}

#[test]
fn domrect_renderer_snapshots_include_real_borders_mutation_and_no_box_cases() {
    let fixture = Fixture::new();
    let app = fixture.open(r#"<html><head><style>
body{margin:0}#box{width:120px;height:30px;padding:5px 7px;border:2px solid black;border-top:3px solid black;border-right:7px solid black;border-bottom:11px solid black}
</style></head><body><div id=box></div><div style='display:none'><div id=hidden></div></div><div id=zero style='position:absolute;left:20px;top:30px;width:0;height:0'></div><img id=image width=10 height=12 alt=Image style='padding:3px 5px;border:2px solid black'><button id=control>Control</button><script>
var box=document.getElementById('box'),r=box.getBoundingClientRect(),x=r.x;
if(!(r instanceof DOMRect)||!(r instanceof DOMRectReadOnly)||r.width!==143||r.height!==54||r.right-r.left!==143||r.bottom-r.top!==54)throw 'real border rectangle';
if(r===box.getBoundingClientRect()||box.getBoundingClientRect.length!==0)throw 'fresh snapshot/method';
var zero=document.getElementById('zero').getBoundingClientRect();if(zero.x!==20||zero.y!==30||zero.width!==0||zero.height!==0)throw 'empty box preserves position';
var image=document.getElementById('image').getBoundingClientRect();if(image.width!==24||image.height!==22)throw 'actual replaced border box';
var control=document.getElementById('control').getBoundingClientRect();if(control.width<=0||control.height<=0)throw 'native control box';
box.style.width='200px';var changed=box.getBoundingClientRect();if(changed.width!==223||r.width!==143)throw 'live layout and stable snapshot';
r.x=987;if(box.getBoundingClientRect().x!==x||changed.x!==x)throw 'snapshot cannot move DOM';
var originalCtor=DOMRect;DOMRect=function(){throw 'mutable binding used';};if(!(box.getBoundingClientRect() instanceof originalCtor))throw 'private canonical prototype';DOMRect=originalCtor;
for(var node of [document.getElementById('hidden'),document.createElement('div')]){var empty=node.getBoundingClientRect();if(empty.x!==0||empty.y!==0||empty.width!==0||empty.height!==0)throw 'genuine no box';}
var caught=false;try{box.getBoundingClientRect.call(document);}catch(e){caught=e.name==='TypeError';}if(!caught)throw 'wrong receiver';
document.title='renderer-domrect-ok';
</script></body></html>"#);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", report(&app));
    assert_eq!(app.document.title, "renderer-domrect-ok");
    let actual = app.page.border_rects[id(&app, "box")].unwrap();
    assert_eq!((actual.width, actual.height), (223, 54));
}

#[test]
fn history_state_native_rectangles_restore_brands_and_coordinates() {
    let fixture = Fixture::new();
    let mut app = fixture.open(r#"<!doctype html><style>#box{width:53px;height:21px}</style>
<div id="box"></div><script>
var rect=document.getElementById('box').getBoundingClientRect(), savedX=rect.x;
var readonly=new DOMRectReadOnly(-0,NaN,-Infinity,-8);
Object.defineProperty(rect,'width',{get:function(){throw 'author width';},enumerable:true});
Object.defineProperty(readonly,'height',{get:function(){throw 'author height';},enumerable:true});
var mutableProto=DOMRect.prototype, readonlyProto=DOMRectReadOnly.prototype;
history.pushState({rect:rect,alias:rect,readonly:readonly},'','#geometry');
rect.x=999;
DOMRect=function(){throw 'author constructor';};
DOMRectReadOnly=function(){throw 'author constructor';};
function checkRectState(state) {
    var restored=state.rect, fixed=state.readonly;
    if(restored!==state.alias||restored===rect||Object.getPrototypeOf(restored)!==mutableProto||
       restored.width!==53||restored.height!==21||restored.x!==savedX)throw 'mutable rectangle snapshot';
    if(fixed===readonly||Object.getPrototypeOf(fixed)!==readonlyProto||
       !Object.is(fixed.x,-0)||!isNaN(fixed.y)||fixed.width!==-Infinity||
       fixed.height!==-8||fixed.left!==-Infinity||fixed.right!==0)throw 'readonly coordinate slots';
    restored.x=1001;
    if(state.alias.x!==1001||rect.x!==999)throw 'rectangle snapshot isolation';
}
var original=history.state;
checkRectState(original);
history.pushState(null,'','#next');
window.addEventListener('popstate',function(event){
    if(!event.isTrusted||event.state!==history.state||event.state===original)throw 'unexpected traversal state';
    checkRectState(event.state);
    document.title='History geometry restored';
});
</script>"#);
    let epoch = app.script_epoch;
    app.history_move(-1);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", report(&app));
    assert_eq!(app.document.title, "History geometry restored");
    assert_eq!(app.script_epoch, epoch);
}

#[test]
fn domrect_scroll_zoom_and_alternate_view_use_the_underlying_rendered_page() {
    let fixture = Fixture::new();
    let mut app = fixture.open(r#"<html><head><style>body{margin:0}#box{width:101px;height:31px;border:1px solid black}#fixed{position:fixed;left:1px;top:7px;width:9px;height:11px}</style></head><body><div id=box></div><div id=fixed></div><div style='height:2000px'></div><script>
function measureRect(){var r=document.getElementById('box').getBoundingClientRect(),f=document.getElementById('fixed').getBoundingClientRect();document.title=r.x+','+r.y+','+r.width+','+r.height+'|'+f.x+','+f.y+','+f.width+','+f.height;}
</script></body></html>"#);
    app.set_zoom(1.5);
    let normal = app.page.border_rects[id(&app, "box")].unwrap();
    let fixed = app.page.border_rects[id(&app, "fixed")].unwrap();
    assert!(fixed.fixed); assert!(!normal.fixed);
    app.set_scroll(123);
    let expected = [normal.x as f64/1.5, (normal.y-123) as f64/1.5, normal.width as f64/1.5, normal.height as f64/1.5,
        fixed.x as f64/1.5, fixed.y as f64/1.5, fixed.width as f64/1.5, fixed.height as f64/1.5];
    for alternate in [false, true] {
        if alternate { app.show_resources(); app.set_scroll(45); }
        let outcome = app.scripting.as_mut().unwrap().console_eval(&mut app.document, &mut app.forms, "measureRect();");
        assert_eq!(outcome.errors, 0, "{}", report(&app));
        let actual: Vec<f64> = app.document.title.split([',','|']).map(|v|v.parse().unwrap()).collect();
        assert_eq!(actual.len(), expected.len());
        for (actual, expected) in actual.into_iter().zip(expected) { assert!((actual-expected).abs()<1e-9, "{actual} != {expected}"); }
    }
}

#[test]
fn domrect_text_inline_union_matches_painted_fragments_and_link_hits() {
    let fixture = Fixture::new();
    let app = fixture.open(r#"<html><head><style>
body { margin: 0 }
#wrap { width: 105px; margin: 18px 30px; transform: translate(4px, 6px) }
#link { background: #4c1882; color: white; padding: 2px 7px 4px 3px; border: 2px solid #18364e }
</style></head><body><div id=wrap><a id=link href='#wrap'>First second third fourth fifth sixth</a></div>
<p><a id=plain href='#wrap'>Plain inline link</a></p><script>
function read(id) {
    var r = document.getElementById(id).getBoundingClientRect();
    if (r.width <= 0 || r.height <= 0 || r.right !== r.x + r.width || r.bottom !== r.y + r.height)
        throw 'empty or inconsistent inline border box';
    return [r.x,r.y,r.width,r.height].join(',');
}
document.title = read('link') + '|' + read('plain');
</script></body></html>"#);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", report(&app));
    let actual: Vec<Vec<i32>> = app.document.title.split('|')
        .map(|rect| rect.split(',').map(|value| value.parse().unwrap()).collect())
        .collect();
    let fragments: Vec<_> = app.page.items.iter().filter_map(|item| match item {
        layout::PaintItem::Rect { x, y, width, height, color: 0x4c1882, .. } =>
            Some((*x, *y, *width, *height)),
        _ => None,
    }).collect();
    assert!(fragments.len() > 1);
    let left = fragments.iter().map(|r| r.0).min().unwrap();
    let top = fragments.iter().map(|r| r.1).min().unwrap();
    let right = fragments.iter().map(|r| r.0 + r.2).max().unwrap();
    let bottom = fragments.iter().map(|r| r.1 + r.3).max().unwrap();
    assert_eq!(actual[0], [left, top, right - left, bottom - top]);
    let plain = &actual[1];
    assert_eq!(app.page.link_node_at(plain[0] + plain[2] / 2, plain[1] + plain[3] / 2),
        Some(id(&app, "plain")));
}

#[test]
fn domrect_measures_nested_inlines_and_rows_and_layout_flush_limit_still_recovers() {
    let fixture = Fixture::new();
    let app = fixture.open("<html><body><span id=s><span id=t>Nested fragment</span></span><script>var s=document.getElementById('s').getBoundingClientRect(),t=document.getElementById('t').getBoundingClientRect();if(!(s.width>0&&s.height>0)||s.x!==t.x||s.y!==t.y||s.width!==t.width||s.height!==t.height)throw 'nested bounds';document.title='nested bounds';</script></body></html>");
    assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", report(&app)); assert_eq!(app.document.title, "nested bounds");
    let app = fixture.open("<html><body><table><tr id=s><td>Cell</td></tr></table><script>var s=document.getElementById('s'),row=s.getBoundingClientRect(),cell=s.firstChild.getBoundingClientRect();document.title=[row.left===cell.left,row.top===cell.top,row.height===cell.height,row.width>=cell.width,row.width>0].join();</script></body></html>");
    assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", report(&app));
    assert_eq!(app.document.title, "true,true,true,true,true");
    let mut app = fixture.open_with_limits(r#"<html><body><div id=box style='width:10px;height:10px'></div><script>
var box=document.getElementById('box');setTimeout(function(){document.title='Recovered '+box.getBoundingClientRect().width;},0);
for(var i=0;i<5;i++){box.style.width=(10+i)+'px';box.getBoundingClientRect();}
</script></body></html>"#,crate::script_geometry::Limits {layouts_per_job:4});
    assert_eq!(app.scripting.as_ref().unwrap().error_count(), 1, "{}", report(&app));
    assert!(report(&app).contains("DOM geometry layout limit reached"));
    assert!(app.poll_script_timer()); assert_eq!(app.document.title, "Recovered 14");
}

#[test]
fn offset_dimensions_use_actual_asymmetric_border_boxes_and_live_zoomed_layout() {
    let fixture=Fixture::new();
    let mut app=fixture.open(r#"<html><head><style>
#box{width:120px;height:30px;padding:5px 7px;border:2px solid black;border-top:3px solid black;border-right:7px solid black;border-bottom:11px solid black}
</style></head><body><div id=box></div><div style='display:none'><div id=hidden></div></div><button id=read type=button>Read</button><script>
var box=document.getElementById('box');
if(box.clientWidth!==134||box.offsetWidth!==143||box.offsetHeight!==54)throw 'asymmetric border box';
if(document.getElementById('hidden').offsetWidth!==0)throw 'hidden no box';
var detached=document.createElement('div');detached.style.width='800px';if(detached.offsetWidth!==0)throw 'detached no box';
box.offsetWidth=1;if(box.offsetWidth!==143)throw 'readonly';
box.style.width='200px';if(box.offsetWidth!==223)throw 'live width';
box.style.width='120px';document.getElementById('read').onclick=function(){document.title=box.offsetWidth+','+box.offsetHeight;};document.title='offset-ready';
</script></body></html>"#);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",report(&app));
    assert_eq!(app.document.title,"offset-ready");
    app.set_zoom(2.0);
    app.activate_control(id(&app,"read"));
    assert_eq!(app.document.title,"143,54","{}",report(&app));
    let client=app.page.client_boxes[id(&app,"box")].unwrap();
    assert_eq!(client.left,4);
    assert_eq!(client.right,14);
    assert_eq!(client.bottom,22);
}

#[test]
fn offset_dimensions_hidden_root_is_zero_and_unmeasured_inline_rejects() {
    let fixture=Fixture::new();
    let app=fixture.open(r#"<html style='display:none'><head><script>
document.title=document.documentElement.offsetWidth+','+document.documentElement.offsetHeight;
</script></head><body>Hidden</body></html>"#);
    assert_eq!(app.document.title,"0,0","{}",report(&app));
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
    let inline=fixture.open(r#"<html><body><span id=s>Ordinary inline text</span><script>document.title=document.getElementById('s').offsetWidth;</script></body></html>"#);
    assert_eq!(inline.scripting.as_ref().unwrap().error_count(),1);
    assert!(report(&inline).contains("unmeasured inline"),"{}",report(&inline));
}

#[test]
fn startup_geometry_uses_loaded_css_and_same_job_mutations() {
    let fixture = Fixture::new();
    std::fs::write(fixture.0.join("geometry.css"),
        "#box{width:120px;height:30px;padding:5px 7px;border:3px solid black}#atomic{display:inline-block;width:40px;height:12px}").unwrap();
    let app = fixture.open(r#"<html><head><link rel=stylesheet href=geometry.css></head><body>
<div id=box></div><span id=inline>Inline text</span><span id=atomic></span><div style='display:none'><div id=hidden>Hidden</div></div>
<script>
var root=document.documentElement, box=document.getElementById('box');
var viewport=root.clientWidth+','+root.clientHeight;
var original=box.clientWidth+','+box.clientHeight+','+box.clientLeft+','+box.clientTop;
for(var i=0;i<50;i++){if(box.clientWidth!==134)throw Error('changed cached width');}
var others=document.getElementById('inline').clientWidth+','+document.getElementById('atomic').clientWidth+','+document.getElementById('hidden').clientHeight;
box.style.width='200px'; var changed=box.clientWidth;
box.style.display='none'; var hidden=box.clientWidth+','+box.clientHeight;
box.style.display='block'; var restored=box.clientWidth;
document.title=viewport+'|'+original+'|'+others+'|'+changed+'|'+hidden+'|'+restored;
</script></body></html>"#);
    assert_eq!(
        app.scripting.as_ref().unwrap().error_count(),
        0,
        "{}",
        report(&app)
    );
    assert_eq!(
        app.document.title,
        format!(
            "{},{}|134,40,3,3|0,40,0|214|0,0|214",
            app.width - 12,
            app.viewport_height()
        )
    );
    assert_eq!(app.page.client_boxes[id(&app, "box")].unwrap().width, 214);
}

#[test]
fn geometry_tracks_resize_zoom_and_resource_view_without_measuring_the_report() {
    let fixture = Fixture::new();
    let mut app = fixture.open(r#"<html><body><button id=read type=button>Measure</button><script>
function measure(){document.title=document.documentElement.clientWidth+','+document.documentElement.clientHeight;}
document.getElementById('read').onclick=measure;
setTimeout(measure,0);
</script></body></html>"#);
    app.resize(812, 600);
    app.set_zoom(2.0);
    app.activate_control(id(&app, "read"));
    assert_eq!(
        app.document.title,
        format!("400,{}", app.viewport_height() / 2)
    );
    app.show_resources();
    app.resize(912, 700);
    app.set_zoom(1.5);
    assert!(app.poll_script_timer());
    assert_eq!(
        app.document.title,
        format!("600,{}", (app.viewport_height() as f64 / 1.5).round())
    );
    assert_eq!(
        app.scripting.as_ref().unwrap().error_count(),
        0,
        "{}",
        report(&app)
    );
}

#[test]
fn native_checkbox_events_and_canceled_clicks_observe_current_css() {
    let fixture = Fixture::new();
    let mut app=fixture.open(r#"<html><head><style>#box{width:10px;height:10px}#c:checked + #box{width:20px}</style></head><body>
<input id=c type=checkbox><div id=box></div><button id=read type=button>Read</button><button id=change type=button>Change</button>
<script>
var c=document.getElementById('c'),box=document.getElementById('box');
var old=box.clientWidth;
c.onclick=function(event){document.title=box.clientWidth; if(!c.checked)event.preventDefault();};
document.getElementById('read').onclick=function(){document.title=box.clientWidth;};
document.getElementById('change').onclick=function(){c.checked=false;document.title=box.clientWidth;};
</script></body></html>"#);
    let checkbox = id(&app, "c");
    app.activate_control(checkbox);
    assert_eq!(app.document.title, "20", "{}", report(&app));
    app.activate_control(checkbox);
    assert_eq!(app.document.title, "10");
    assert!(
        app.forms.controls[&checkbox].checked,
        "canceled click restores checked state"
    );
    app.activate_control(id(&app, "read"));
    assert_eq!(app.document.title, "20");
    app.activate_control(id(&app, "change"));
    assert_eq!(app.document.title, "10");
    assert_eq!(
        app.scripting.as_ref().unwrap().error_count(),
        0,
        "{}",
        report(&app)
    );
}

#[test]
fn excessive_script_layout_flushes_stop_the_job_and_next_timer_recovers() {
    let fixture = Fixture::new();
    let mut app = fixture.open_with_limits(
        r#"<html><body><div id=box style='width:10px;height:10px'></div><script>
var box=document.getElementById('box');
setTimeout(function(){document.title='Recovered '+box.clientWidth;},0);
for(var i=0;i<5;i++){box.style.width=(10+i)+'px';var measured=box.clientWidth;}
</script></body></html>"#,crate::script_geometry::Limits {layouts_per_job:4},
    );
    assert_eq!(
        app.scripting.as_ref().unwrap().error_count(),
        1,
        "{}",
        report(&app)
    );
    assert!(report(&app).contains("DOM geometry layout limit reached"));
    assert!(app.poll_script_timer());
    assert_eq!(app.document.title, "Recovered 14");
}

#[test]
fn generous_normal_geometry_policy_measures_many_mutations_without_maximum_preallocation(){
    let fixture=Fixture::new();let app=fixture.open(r#"<html><body><div id=box style='width:10px;height:10px'></div><script>
var box=document.getElementById('box');for(var i=0;i<128;i++){box.style.width=(10+i)+'px';if(box.clientWidth!==10+i||box.getBoundingClientRect().width!==10+i)throw 'measured mutation';}document.title='Generous geometry ready';
</script></body></html>"#);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",report(&app));assert_eq!(app.document.title,"Generous geometry ready");assert!(app.geometry_limits.layouts_per_job>=1024);
}

#[test]
fn measured_horizontal_panel_scroll_width_actual_app() {
    let fixture = Fixture::new();
    let app = fixture.open(r#"<html><head><style>
body { margin: 0 }
#panel { position: relative; width: 100px; height: 30px; overflow: auto }
#link { position: absolute; left: 180px; top: 0; width: 40px; height: 10px }
</style></head><body><div id=panel><a id=link href=#target>go</a></div><script>
var panel=document.getElementById('panel');
if(panel.clientWidth!==100||panel.scrollWidth!==220)throw 'horizontal panel width';
var link=document.getElementById('link');
link.style.left='20px';
if(panel.scrollWidth!==100)throw 'live horizontal shrink';
link.style.left='180px';
if(panel.scrollWidth!==220)throw 'live horizontal grow';
link.style.transform='translate(20px, 0px)';
if(panel.scrollWidth!==240)throw 'translated horizontal extent';
document.title='horizontal-width-measured';
</script></body></html>"#);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", report(&app));
    assert_eq!(app.document.title, "horizontal-width-measured");
}

#[test]
fn visible_overflow_element_scroll_width_drives_actual_app_widget() {
    let fixture = Fixture::new();
    let app = fixture.open(r#"<html><head><style>
body { margin: 0 }
#panel { position: relative; width: 100px; height: 30px; overflow: visible }
#link { position: absolute; left: 180px; top: 0; width: 40px; height: 10px }
</style></head><body><div id=panel><a id=link href=#target>go</a></div><script>
var panel=document.getElementById('panel'),link=document.getElementById('link');
if(panel.clientWidth!==100||panel.scrollWidth!==220)throw 'visible measured extent';
link.style.left='20px';
if(panel.scrollWidth!==100)throw 'visible live shrink';
link.style.left='180px';
if(panel.scrollWidth!==220)throw 'visible live grow';
document.title='visible-width-widget-ready';
</script></body></html>"#);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", report(&app));
    assert_eq!(app.document.title, "visible-width-widget-ready");
}

#[test]
fn measured_root_scroll_width_tracks_actual_app_horizontal_extent() {
    let fixture = Fixture::new();
    let app = fixture.open(r#"<!doctype html><html><head><style>
body { margin: 0 }
#marker { position: absolute; left: 1200px; top: 5px; width: 40px; height: 15px; background: red }
#clip { position: relative; width: 100px; height: 20px; overflow: hidden }
#hidden { position: absolute; left: 2000px; width: 40px; height: 10px }
#fixed { position: fixed; left: 1500px; top: 20px; width: 30px; height: 10px }
</style></head><body><div id=marker></div><div id=clip><div id=hidden></div></div><div id=fixed></div><script>
var root=document.documentElement, marker=document.getElementById('marker');
if(root.clientWidth>=1200||root.scrollWidth!==1240)throw 'measured horizontal viewport overflow';
marker.style.left='100px';
if(root.scrollWidth!==root.clientWidth)throw 'live viewport shrink';
marker.style.left='1200px';
if(root.scrollWidth!==1240)throw 'live viewport grow';
document.title='root-width-measured';
</script></body></html>"#);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", report(&app));
    assert_eq!(app.document.title, "root-width-measured");
    let guarded = fixture.open("<!doctype html><html style='overflow:hidden'><body><script>document.documentElement.scrollWidth;document.title='unmeasured';</script></body></html>");
    assert_eq!(guarded.scripting.as_ref().unwrap().error_count(), 1, "{}", report(&guarded));
    assert!(report(&guarded).contains("unsupported viewport overflow propagation"));
    assert_ne!(guarded.document.title, "unmeasured");
}

#[test]
fn hidden_panel_scroll_width_zero_then_live_measured_actual_app() {
    let fixture = Fixture::new();
    let app = fixture.open(r#"<!doctype html><html><head><style>
body { margin: 0 }
#panel { display: none; position: relative; width: 100px; height: 30px; overflow: auto }
#child { position: absolute; left: 180px; width: 40px; height: 10px }
</style></head><body><div id=panel><div id=child></div></div><script>
var panel=document.getElementById('panel');
if(panel.scrollWidth!==0||panel.clientWidth!==0)throw 'hidden panel should have no box';
panel.style.display='block';
if(panel.clientWidth!==100||panel.scrollWidth!==220)throw 'revealed panel measured width';
panel.style.display='none';
if(panel.scrollWidth!==0)throw 'live hidden panel width';
panel.style.display='block';
if(panel.scrollWidth!==220)throw 'restored measured width';
document.title='hidden-width-widget-ready';
</script></body></html>"#);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", report(&app));
    assert_eq!(app.document.title, "hidden-width-widget-ready");
    let guarded = fixture.open("<!doctype html><html><body><div id=reverse style='display:flex;flex-direction:row-reverse;width:40px;overflow:auto'><div style='width:100px;flex:none'></div></div><script>document.title='reverse '+document.getElementById('reverse').scrollWidth;</script></body></html>");
    assert_eq!(guarded.scripting.as_ref().unwrap().error_count(), 0, "{}", report(&guarded));
    assert_eq!(guarded.document.title, "reverse 100");
}

#[test]
fn clipped_unknown_transform_keeps_outer_scroll_area_measurable() {
    let fixture = Fixture::new();
    let app = fixture.open(r#"<!doctype html><html><head><style>
body { margin: 0 }
#section { width: 100px; height: 60px }
#clip { width: 14px; height: 28px; overflow: hidden }
#circle { width: 28px; height: 0; transform: rotate(45deg) }
</style></head><body><div id=section><div id=clip><div id=circle></div></div></div><script>
var section=document.getElementById('section');
if(section.scrollHeight!==60||section.scrollWidth!==100)throw 'clipped outer area';
document.title='clipped-unknown-transform-ready';
</script></body></html>"#);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{}", report(&app));
    assert_eq!(app.document.title, "clipped-unknown-transform-ready");
    let guarded = fixture.open("<!doctype html><html><body><div id=section><div style='width:28px;height:28px;transform:rotate(45deg)'></div></div><script>document.getElementById('section').scrollHeight;document.title='unmeasured';</script></body></html>");
    assert_eq!(guarded.scripting.as_ref().unwrap().error_count(), 1, "{}", report(&guarded));
    assert!(report(&guarded).contains("unsupported scrolling-area origin geometry"));
}
