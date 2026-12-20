//! Original ordinary-box radius pixel reductions. No native input, framework,
//! network, reference renderer or claim of rounded borders/descendant clipping.
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

// Byte-exact source of the frozen EC two-width headless RED fixture.
const ORIGINAL: &str = r##"<!doctype html>
<html><head><meta charset="utf-8"><title>Original radius baseline</title>
<style>
html { background:#ffffff; }
body { margin:0; padding:0; background:#ffffff; color:#000000; font-size:14px; }
#origin { display:block; margin:0; padding:0; border:0; width:32px; height:4px; background:#ff00ff; }
.box { display:block; width:80px; height:40px; margin:16px 0 0 24px; padding:0; border:0; background:#1464dc; }
#literal { border-radius:8px; }
#variable { --r:8px; border-radius:var(--r); }
#square { border-radius:0; }
.metric { margin:8px 0 0 24px; }
</style></head><body>
<div id="origin"></div>
<div class="box" id="literal"></div>
<div class="box" id="variable"></div>
<div class="box" id="square"></div>
<p class="metric" id="m-origin">ORIGIN_PENDING</p>
<p class="metric" id="m-literal">LITERAL_PENDING</p>
<p class="metric" id="m-variable">VARIABLE_PENDING</p>
<p class="metric" id="m-square">SQUARE_PENDING</p>
<script>
function reportBox(id) {
  var rect = document.getElementById(id).getBoundingClientRect();
  document.getElementById('m-' + id).textContent = 'MEASURE ' + id + ' ' +
    rect.x + ' ' + rect.y + ' ' + rect.width + ' ' + rect.height;
}
reportBox('origin');
reportBox('literal');
reportBox('variable');
reportBox('square');
</script></body></html>
"##;

struct Fixture(PathBuf);
impl Fixture {
    fn new(source: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!("chezcat-radius-{}-{}.html",
            std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::write(&path, source).unwrap();
        Self(path)
    }

    fn open(&self, width: i32) -> App {
        let mut app = App::new();
        app.resize(width, 480);
        app.set_javascript_enabled(true);
        app.open(&self.0);
        assert!(!app.failed && !app.is_loading(), "{}", app.status);
        assert_eq!(app.scripting.as_ref().unwrap().error_count(), 0, "{:?}", app.events);
        app
    }
}
impl Drop for Fixture {
    fn drop(&mut self) { let _ = std::fs::remove_file(&self.0); }
}

fn id(app: &App, name: &str) -> usize {
    (0..app.document.nodes.len()).find(|&node| app.document.attr(node, "id") == Some(name)).unwrap()
}
fn rect(app: &App, name: &str) -> crate::layout::BorderRect {
    app.page.border_rects[id(app, name)].expect("Original node has a real border box")
}
fn pixel(app: &App, canvas: &Canvas, x: i32, y: i32) -> u32 {
    let y = app.content_top() + y - app.scroll;
    assert!(x >= 0 && y >= 0 && (x as usize) < canvas.width && (y as usize) < canvas.height);
    canvas.pixels[y as usize * canvas.width + x as usize]
}
fn corners(app: &App, canvas: &Canvas, name: &str, color: u32) {
    let r = rect(app, name);
    for dx in [0, r.width - 2] { for dy in [0, r.height - 2] {
        for x in 0..2 { for y in 0..2 {
            assert_eq!(pixel(app, canvas, r.x + dx + x, r.y + dy + y), color,
                "{name}: relative corner ({},{})", dx + x, dy + y);
        }}
    }}
}

#[test]
fn css_radius_actual_app_original_two_width_pixels_and_live_zero() {
    let fixture = Fixture::new(ORIGINAL);
    // Keep the original baseline bytes unchanged. A separate live reduction
    // adds one initially inactive author rule, using the same supported class
    // mutation path as the existing custom-property App regression.
    let live_source = ORIGINAL.replace("</style>", "#variable.zero { --r:0; }\n</style>");
    let live_fixture = Fixture::new(&live_source);
    for width in [640, 1280] {
        let app = fixture.open(width);
        let canvas = app.draw();
        assert_eq!(pixel(&app, &canvas, 0, 0), 0xff00ff, "Actual page origin witness");
        for (name, y) in [("literal", 20), ("variable", 76), ("square", 132)] {
            let r = rect(&app, name);
            assert_eq!((r.x, r.y, r.width, r.height), (24, y, 80, 40), "{width}: {name}");
            assert_eq!(pixel(&app, &canvas, r.x + 40, r.y + 20), 0x1464dc);
            for (x, y) in [(r.x - 1, r.y + 20), (r.x + 80, r.y + 20),
                (r.x + 40, r.y - 1), (r.x + 40, r.y + 40)] {
                assert_eq!(pixel(&app, &canvas, x, y), 0xffffff);
            }
        }
        corners(&app, &canvas, "square", 0x1464dc);
        corners(&app, &canvas, "literal", 0xffffff);
        corners(&app, &canvas, "variable", 0xffffff);
        for y in -2..42 { for x in -2..82 {
            assert_eq!(pixel(&app, &canvas, 24 + x, 20 + y), pixel(&app, &canvas, 24 + x, 76 + y));
        }}
        let mut app = live_fixture.open(width);
        let canvas = app.draw();
        corners(&app, &canvas, "variable", 0xffffff);
        corners(&app, &canvas, "literal", 0xffffff);
        corners(&app, &canvas, "square", 0x1464dc);
        let geometry = |app: &App| ["literal", "variable", "square"].map(|name| {
            let r = rect(app, name);
            (r.x, r.y, r.width, r.height)
        });
        let expected = [(24, 20, 80, 40), (24, 76, 80, 40), (24, 132, 80, 40)];
        assert_eq!(geometry(&app), expected);
        let outcome = app.scripting.as_mut().unwrap().console_eval(&mut app.document, &mut app.forms,
            "document.getElementById('variable').className='box zero'");
        assert_eq!(outcome.errors, 0, "{}", app.scripting.as_ref().unwrap().report());
        assert!(outcome.layout_changed);
        app.reflow();
        assert_eq!(geometry(&app), expected);
        let canvas = app.draw();
        corners(&app, &canvas, "variable", 0x1464dc);
        corners(&app, &canvas, "literal", 0xffffff);
        corners(&app, &canvas, "square", 0x1464dc);
        assert_eq!(pixel(&app, &canvas, 64, 96), 0x1464dc);
        assert!(app.forms.controls.is_empty());
        assert!(!app.scripting.as_ref().unwrap().has_navigation_request());
    }
}

#[test]
fn css_radius_actual_app_final_size_translation_clip_and_existing_fallbacks() {
    let fixture = Fixture::new(r#"<!doctype html><html><head><style>
html,body{margin:0;padding:0;background:white}
#clip{position:absolute;left:20px;top:20px;width:60px;height:50px;overflow:hidden}
#moved{width:80px;height:40px;background:#1464dc;border-radius:8px;transform:translate(12px,5px)}
#row{position:absolute;left:120px;top:20px;display:flex;align-items:stretch;width:80px;height:60px}
#stretch{width:30px;background:#1464dc;border-radius:1000px}
.bordered{position:absolute;top:20px;width:40px;height:24px;border:2px solid red;border-right-color:blue;background:#1464dc}
#bordered{left:220px;border-radius:8px}#plain{left:280px;border-radius:0}
#unsupported{position:absolute;left:340px;top:20px;width:40px;height:24px;background:#1464dc;border-radius:50%}
#parent{position:absolute;left:340px;top:100px;width:40px;height:24px;background:#1464dc;border-radius:8px;overflow:hidden}
#child{width:3px;height:3px;background:red}
</style></head><body><div id=clip><div id=moved></div></div><div id=row><div id=stretch></div></div>
<div id=bordered class=bordered></div><div id=plain class=bordered></div><div id=unsupported></div>
<div id=parent><div id=child></div></div></body></html>"#);
    let app = fixture.open(640);
    let moved = rect(&app, "moved");
    assert_eq!((moved.x, moved.y, moved.width, moved.height), (20, 20, 80, 40), "Raw offset geometry is unchanged");
    let visual = app.page.visual_border_rects[id(&app, "moved")].unwrap();
    assert_eq!((visual.x, visual.y), (32.0, 25.0));
    let canvas = app.draw();
    assert_eq!(pixel(&app, &canvas, 32, 25), 0xffffff);
    assert_eq!(pixel(&app, &canvas, 72, 45), 0x1464dc);
    assert_eq!(pixel(&app, &canvas, 80, 45), 0xffffff, "The ancestor's existing rectangle clip still applies");
    let stretch = rect(&app, "stretch");
    assert_eq!((stretch.x, stretch.y, stretch.width, stretch.height), (120, 20, 30, 60));
    assert_eq!(pixel(&app, &canvas, 120, 20), 0xffffff);
    assert_eq!(pixel(&app, &canvas, 135, 50), 0x1464dc);
    let bordered = rect(&app, "bordered");
    let plain = rect(&app, "plain");
    assert_eq!((bordered.width, bordered.height), (plain.width, plain.height));
    assert_eq!(pixel(&app, &canvas, bordered.x + bordered.width - 1, bordered.y + bordered.height / 2), 0x0000ff);
    assert_eq!(pixel(&app, &canvas, bordered.x + bordered.width / 2, bordered.y), 0xff0000);
    for y in 0..plain.height { for x in 0..plain.width {
        assert_eq!(pixel(&app, &canvas, bordered.x + x, bordered.y + y),
            pixel(&app, &canvas, plain.x + x, plain.y + y), "Unequal border colors retain the square fallback");
    }}
    corners(&app, &canvas, "unsupported", 0x1464dc);
    assert_eq!(pixel(&app, &canvas, 340, 100), 0xff0000, "Radius does not introduce descendant clipping");
}

#[test]
fn css_radius_actual_app_relative_length_and_zoom_keep_real_box_geometry() {
    let fixture = Fixture::new(r#"<!doctype html><html><head><style>
html{font-size:20px}body{margin:0;padding:0;background:white}
.box{position:absolute;top:20px;width:80px;height:40px;background:#1464dc}
#literal{left:20px;border-radius:8px}#relative{left:140px;border-radius:.4rem}
</style></head><body><div id=literal class=box></div><div id=relative class=box></div></body></html>"#);
    let mut app = fixture.open(640);
    for zoom in [1.0, 2.0] {
        app.set_zoom(zoom);
        let a = rect(&app, "literal");
        let b = rect(&app, "relative");
        assert_eq!((a.width, a.height), ((80.0 * zoom) as i32, (40.0 * zoom) as i32));
        assert_eq!((a.width, a.height), (b.width, b.height));
        let canvas = app.draw();
        corners(&app, &canvas, "literal", 0xffffff);
        corners(&app, &canvas, "relative", 0xffffff);
        for y in 0..a.height { for x in 0..a.width {
            assert_eq!(pixel(&app, &canvas, a.x + x, a.y + y), pixel(&app, &canvas, b.x + x, b.y + y));
        }}
    }
}

#[test]
fn rounded_image_content_original_app_pixels_links_scroll_resize_and_draw_cost() {
    let fixture = Fixture::new(r#"<!doctype html><html><head><style>
html,body{margin:0;padding:0;background:#c86432}
img{display:block;position:absolute;left:20px;top:100px;width:160px;height:80px;border:0;padding:0;object-fit:fill}
#square{left:220px;border-radius:0}#round{border-radius:24px}
#tail{height:1800px}
</style></head><body><a id=link href=#target><img id=round alt='Rounded thumbnail'></a><img id=square alt='Square control'><div id=tail></div>
<script>var clicks=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted image link';e.preventDefault();clicks++;document.title='Image link '+clicks;};</script>
</body></html>"#);
    let mut app = fixture.open(640);
    app.resize(640, 720);
    // Supply original decoded pixels directly to the existing document-owned
    // binding. This tests native presentation, not loading or a live website.
    let bitmap = std::sync::Arc::new(Bitmap { width: 128, height: 64, pixels: vec![0xff1464dc; 128 * 64] });
    for name in ["round", "square"] { app.images.insert(id(&app, name), bitmap.clone()); }
    app.reflow();
    let check = |a: &App| {
        let round = rect(a, "round"); let square = rect(a, "square");
        assert_eq!((round.x, round.y, round.width, round.height), (20, 100, 160, 80));
        assert_eq!((square.x, square.y, square.width, square.height), (220, 100, 160, 80));
        let canvas = a.draw();
        for (x, y) in [(100, 140), (300, 140), (220, 100), (379, 179)] {
            assert_eq!(pixel(a, &canvas, x, y), 0x1464dc);
        }
        assert_eq!(pixel(a, &canvas, 19, 140), 0xc86432);
        assert_eq!(a.page.link_node_at(100, 140), Some(id(a, "link")));
        let corners = [(20,100),(179,100),(20,179),(179,179)].map(|(x,y)|pixel(a,&canvas,x,y));
        println!("rounded image witness: corners={corners:06x?} square={:06x} center={:06x}", pixel(a,&canvas,220,100),pixel(a,&canvas,100,140));
        canvas
    };
    let original = check(&app);
    let mut times = Vec::new();
    for _ in 0..7 {
        let start = std::time::Instant::now();
        let mut last = None;
        for _ in 0..3 { last = Some(std::hint::black_box(app.draw())); }
        times.push(start.elapsed().as_micros());
        assert_eq!(last.unwrap().pixels, original.pixels);
    }
    times.sort_unstable();
    println!("rounded image witness: median_us_per_3_draws={} batches={times:?}", times[3]);
    for (width, height) in [(600,760),(640,720)] {
        app.resize(width,height);app.set_scroll(30);assert_eq!(app.scroll,30);let _=check(&app);
        let (x,y)=(100,app.content_top()+140-app.scroll);
        let (action,hit)=app.primary_anchor_down(x,y,false);assert!(matches!(action,PlatformAction::None));
        let hit=hit.unwrap();assert!(app.anchor_hit_valid(&hit,x,y,false,0));app.pointer_cancel();
        let mouse=crate::scripting::AnchorMouseInput{screen_x:x as f64,screen_y:y as f64,..Default::default()};
        assert!(matches!(app.activate_anchor(hit,x,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));
    }
    assert_eq!(app.document.title,"Image link 2");
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}

#[test]
fn rounded_image_content_actual_app_zoom_live_zero_and_edge_fallbacks() {
    let fixture=Fixture::new(r#"<!doctype html><html><head><style>
html,body{margin:0;padding:0;background:#c86432}
img{display:block;position:absolute;top:20px;width:80px;height:40px;border:0;padding:0}
#round{left:20px;border-radius:8px}#round.zero{border-radius:0}
#unsupported{left:120px;border-radius:50%}#padded{left:220px;padding:4px;border-radius:8px}
#clip{position:absolute;left:20px;top:100px;width:60px;height:50px;overflow:hidden}
#moved{left:0;top:0;border-radius:8px;transform:translate(12px,5px)}
</style></head><body><img id=round alt='Rounded'><img id=unsupported alt='Unsupported radius'><img id=padded alt='Padded'><div id=clip><img id=moved alt='Clipped rounded'></div></body></html>"#);
    for zoom in [1.0,2.0] {
        let mut app=fixture.open(640);app.set_zoom(zoom);
        let bitmap=std::sync::Arc::new(Bitmap{width:8,height:4,pixels:vec![0xff1464dc;32]});
        for name in ["round","unsupported","padded","moved"] {app.images.insert(id(&app,name),bitmap.clone());}app.reflow();
        let r=rect(&app,"round");let canvas=app.draw();
        assert_eq!((r.width,r.height),((80.0*zoom)as i32,(40.0*zoom)as i32));
        assert_eq!(pixel(&app,&canvas,r.x,r.y),0xc86432);
        assert_eq!(pixel(&app,&canvas,r.x+r.width/2,r.y+r.height/2),0x1464dc);
        for name in ["unsupported","padded"] {
            let (x,y)=app.page.items.iter().find_map(|item|match item{layout::PaintItem::Image{node,x,y,..}if *node==id(&app,name)=>Some((*x,*y)),_=>None}).unwrap();
            assert_eq!(pixel(&app,&canvas,x,y),if name=="padded"{0xc86432}else{0x1464dc},
                "Uniform padding uses the inner curve; unsupported percentage stays square");
        }
        let moved=app.page.visual_border_rects[id(&app,"moved")].unwrap();
        assert_eq!(pixel(&app,&canvas,moved.x as i32,moved.y as i32),0xc86432);
        assert_eq!(pixel(&app,&canvas,(80.0*zoom)as i32,(125.0*zoom)as i32),0xc86432,"Existing ancestor clip still applies");
        let outcome=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"document.getElementById('round').className='zero'");
        assert_eq!(outcome.errors,0);assert!(outcome.layout_changed);app.reflow();
        assert_eq!(pixel(&app,&app.draw(),r.x,r.y),0x1464dc);
        assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
    }
}

#[test]
fn rounded_native_thumbnail_grid_original_app_pixels_links_scroll_resize_and_draw_cost() {
    let mut source = String::from(r#"<!doctype html><html><head><style>
html,body{margin:0;padding:0;background:#c86432}
img{display:block;position:absolute;width:64px;height:48px;border:0;padding:0;object-fit:fill;border-radius:12px}
#thumb0{border-radius:0}#tail{height:1800px}
</style></head><body>"#);
    for n in 0..64 {
        let image = format!("<img id=thumb{n} alt='Thumbnail {n}' style='left:{}px;top:{}px'>", 20 + (n % 8) * 68, 100 + (n / 8) * 56);
        if n == 1 { source.push_str("<a id=gridlink href=#target>"); }
        source.push_str(&image);
        if n == 1 { source.push_str("</a>"); }
    }
    source.push_str(r#"<div id=tail></div><script>var clicks=0;document.getElementById('gridlink').onclick=function(e){if(!e.isTrusted)throw 'trusted thumbnail link';e.preventDefault();clicks++;document.title='Grid link '+clicks;};</script></body></html>"#);
    let fixture = Fixture::new(&source);
    let mut app = fixture.open(640); app.resize(640,720);
    let opaque = std::sync::Arc::new(Bitmap {width:64,height:48,pixels:vec![0xff1464dc;64*48]});
    for n in 0..64 {
        let bitmap = if n == 2 || n == 3 { std::sync::Arc::new(Bitmap {width:64,height:48,pixels:vec![if n==2 {0x801464dc} else {0x001464dc};64*48]}) } else { opaque.clone() };
        app.images.insert(id(&app,&format!("thumb{n}")),bitmap);
    }
    app.reflow();
    let check = |a:&App| {
        let canvas = a.draw();
        for n in 0..64 {
            let r=rect(a,&format!("thumb{n}"));let x=20+(n%8)*68;let y=100+(n/8)*56;
            assert_eq!((r.x,r.y,r.width,r.height),(x,y,64,48));
            let center=if n==2 {0x6e6487} else if n==3 {0xc86432} else {0x1464dc};
            assert_eq!(pixel(a,&canvas,x+32,y+24),center,"center {n}");
            for (dx,dy) in [(0,0),(63,0),(0,47),(63,47)] {assert_eq!(pixel(a,&canvas,x+dx,y+dy),if n==0 {0x1464dc} else {0xc86432},"corner {n}");}
        }
        assert_eq!(a.page.link_node_at(120,124),Some(id(a,"gridlink")));
        let mut hash=0xcbf29ce484222325u64;
        for y in 100..540 { for x in 0..580 {hash=(hash^u64::from(pixel(a,&canvas,x,y))).wrapping_mul(0x100000001b3);} }
        println!("native thumbnail witness: image_region_hash={hash:016x} thumbnails=64 corners_centers_geometry_links=PASS");
        (canvas,hash)
    };
    let (original,hash)=check(&app);let mut times=Vec::new();
    for _ in 0..7 {let start=std::time::Instant::now();let mut last=None;for _ in 0..3 {last=Some(std::hint::black_box(app.draw()));}times.push(start.elapsed().as_micros());assert_eq!(last.unwrap().pixels,original.pixels);}
    times.sort_unstable();println!("native thumbnail witness: median_us_per_3_draws={} batches={times:?}",times[3]);
    for (width,height) in [(600,760),(640,720)] {
        app.resize(width,height);app.set_scroll(30);assert_eq!(app.scroll,30);assert_eq!(check(&app).1,hash);
        let (x,y)=(120,app.content_top()+124-app.scroll);let (action,hit)=app.primary_anchor_down(x,y,false);assert!(matches!(action,PlatformAction::None));
        let hit=hit.unwrap();assert!(app.anchor_hit_valid(&hit,x,y,false,0));app.pointer_cancel();
        let mouse=crate::scripting::AnchorMouseInput{screen_x:x as f64,screen_y:y as f64,..Default::default()};
        assert!(matches!(app.activate_anchor(hit,x,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));
    }
    assert_eq!(app.document.title,"Grid link 2");assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}


// Frozen native App observation: the corner count reports the defect without
// treating its presence as acceptance. Geometry, content, input and stability
// checks apply to both builds. The separate regression requires zero leaks.
fn uniform_edge_image_app_witness() -> usize {
    let fixture=Fixture::new(r#"<!doctype html><html><head><style>
html,body{margin:0;padding:0;background:#c86432}
img{display:block;position:absolute;top:100px;width:64px;height:48px;padding:14px;border:0;border-radius:28px;background:#32a050}
#pad{left:20px}#border{left:140px;padding:10px;border:4px solid #f0d020}
#thick{left:260px;padding:0;border:14px solid #f0d020}
#square{left:380px;border-radius:0}
#large{left:20px;top:220px;border-radius:1000px}
#alpha{left:140px;top:220px}
#tail{height:1800px}
</style></head><body><a id=edgelink href=#target><img id=pad alt='Padded thumbnail'></a>
<img id=border alt='Bordered thumbnail'><img id=thick alt='Thick border'>
<img id=square alt='Square control'><img id=large alt='Overlapping radius'><img id=alpha alt='Alpha thumbnail'><div id=tail></div>
<script>var clicks=0;document.getElementById('edgelink').onclick=function(e){if(!e.isTrusted)throw 'trusted edge link';e.preventDefault();clicks++;document.title='Edge link '+clicks;};</script>
</body></html>"#);
    let mut app=fixture.open(640);app.resize(640,720);
    let opaque=std::sync::Arc::new(Bitmap{width:64,height:48,pixels:vec![0xff1464dc;64*48]});
    for name in ["pad","border","thick","square","large","alpha"] {
        app.images.insert(id(&app,name),if name=="alpha" {std::sync::Arc::new(Bitmap{width:64,height:48,pixels:vec![0x801464dc;64*48]})}else{opaque.clone()});
    }
    app.reflow();
    let check=|a:&App| {
        let canvas=a.draw();let mut leaks=0;let mut values=Vec::new();
        for (name,x,y) in [("pad",20,100),("border",140,100),("thick",260,100),("square",380,100),("large",20,220),("alpha",140,220)] {
            let r=rect(a,name);assert_eq!((r.x,r.y,r.width,r.height),(x,y,92,76),"{name}");
            let (cx,cy,w,h)=a.page.items.iter().find_map(|item|match item{layout::PaintItem::Image{node,x,y,width,height,..}if *node==id(a,name)=>Some((*x,*y,*width,*height)),_=>None}).unwrap();
            assert_eq!((cx,cy,w,h),(x+14,y+14,64,48),"{name}");
            let center=if name=="alpha" {0x238296}else{0x1464dc};
            assert_eq!(pixel(a,&canvas,cx+32,cy+24),center,"center {name}");
            for (dx,dy) in [(0,0),(63,0),(0,47),(63,47)] {
                let value=pixel(a,&canvas,cx+dx,cy+dy);values.push(value);
                if name=="square" {assert_eq!(value,center);}else{
                    let backing=if name=="thick"{0xf0d020}else{0x32a050};
                    assert!(value==center || value==backing,"unexpected content corner {name}: {value:06x}");
                    if value!=backing {leaks+=1;}
                }
            }
            assert_eq!(pixel(a,&canvas,x-1,y+38),0xc86432);
            assert_eq!(pixel(a,&canvas,x+46,y),if name=="border"||name=="thick"{0xf0d020}else{0x32a050});
        }
        assert_eq!(a.page.link_node_at(66,138),Some(id(a,"edgelink")));
        println!("uniform edge witness: leaks={leaks} corners={values:06x?} geometry_centers_border_links=PASS");
        (canvas,leaks)
    };
    let(original,leaks)=check(&app);let mut times=Vec::new();
    for _ in 0..7 {let start=std::time::Instant::now();let mut last=None;for _ in 0..3{last=Some(std::hint::black_box(app.draw()));}times.push(start.elapsed().as_micros());assert_eq!(last.unwrap().pixels,original.pixels);}
    times.sort_unstable();println!("uniform edge witness: median_us_per_3_draws={} batches={times:?}",times[3]);
    for(width,height)in[(600,760),(640,720)] {
        app.resize(width,height);app.set_scroll(30);assert_eq!(app.scroll,30);assert_eq!(check(&app).1,leaks);
        let(x,y)=(66,app.content_top()+138-app.scroll);let(action,hit)=app.primary_anchor_down(x,y,false);assert!(matches!(action,PlatformAction::None));
        let hit=hit.unwrap();assert!(app.anchor_hit_valid(&hit,x,y,false,0));app.pointer_cancel();
        let mouse=crate::scripting::AnchorMouseInput{screen_x:x as f64,screen_y:y as f64,..Default::default()};
        assert!(matches!(app.activate_anchor(hit,x,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));
    }
    assert_eq!(app.document.title,"Edge link 2");assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
    leaks
}

#[test]
fn uniform_edge_image_original_app_observation_pixels_links_scroll_resize_and_draw_cost(){let _=uniform_edge_image_app_witness();}

#[test]
fn uniform_edge_image_actual_app_requires_clipped_content_and_matching_decoration() {
    assert_eq!(uniform_edge_image_app_witness(),0,"Rounded content must not leak into its excluded corners");
}

#[test]
fn uniform_edge_image_actual_app_zoom_live_size_zero_and_unsupported_controls() {
    let fixture=Fixture::new(r#"<!doctype html><html><head><style>
html,body{margin:0;padding:0;background:#c86432}
img{display:block;position:absolute;top:20px;width:64px;height:48px;padding:10px;border:4px solid #f0d020;border-radius:28px}
#good{left:20px;background:#32a050}#good.narrow{width:16px;height:96px}#good.zero{border-radius:0}
#unequal{left:140px;background:#32a050;border-right-color:blue}
#bare{left:260px}#percent{left:380px;background:#32a050;border-radius:50%}
#ellipse{left:500px;background:#32a050;border-radius:28px/20px}
#exhausted{left:620px;background:#32a050;border-radius:8px}
</style></head><body><img id=good alt='Rounded'><img id=unequal alt='Unequal border'><img id=bare alt='No backing color'><img id=percent alt='Percentage'><img id=ellipse alt='Ellipse'><img id=exhausted alt='Zero inner radius'></body></html>"#);
    for zoom in [1.0,2.0] {
        let mut app=fixture.open(1600);app.set_zoom(zoom);
        // A smaller decoded bitmap takes the existing filtered sampling path.
        let bitmap=std::sync::Arc::new(Bitmap{width:16,height:12,pixels:vec![0xff1464dc;16*12]});
        for name in ["good","unequal","bare","percent","ellipse","exhausted"]{app.images.insert(id(&app,name),bitmap.clone());}app.reflow();
        let content=|a:&App,name:&str|a.page.items.iter().find_map(|item|match item{layout::PaintItem::Image{node,x,y,width,height,..}if *node==id(a,name)=>Some((*x,*y,*width,*height)),_=>None}).unwrap();
        let canvas=app.draw();
        for name in ["good","unequal","bare","percent","ellipse","exhausted"] {
            let(x,y,w,h)=content(&app,name);assert_eq!((w,h),((64.0*zoom)as i32,(48.0*zoom)as i32));
            assert_eq!(pixel(&app,&canvas,x,y),if name=="good"{0x32a050}else if name=="bare"{0xc86432}else{0x1464dc},"{name} at {zoom}");
            assert_eq!(pixel(&app,&canvas,x+w/2,y+h/2),0x1464dc);
        }
        for (class,w,h,corner)in[("narrow",16,96,0x32a050),("zero",64,48,0x1464dc)] {
            let outcome=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,&format!("document.getElementById('good').className='{class}'"));
            assert_eq!(outcome.errors,0);assert!(outcome.layout_changed);app.reflow();
            let(x,y,cw,ch)=content(&app,"good");assert_eq!((cw,ch),((w as f32*zoom)as i32,(h as f32*zoom)as i32));
            let canvas=app.draw();assert_eq!(pixel(&app,&canvas,x,y),corner);assert_eq!(pixel(&app,&canvas,x+cw/2,y+ch/2),0x1464dc);
        }
        assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);assert!(app.forms.controls.is_empty());
    }
}

// Frozen unchanged native App: report incorrect corners while independently
// enforcing centers, transparent padding, geometry, links, scroll and resizing.
fn transparent_border_original_app_witness() -> usize {
    let fixture=Fixture::new(r#"<!doctype html><html><head><style>
html,body{margin:0;padding:0;background:#c86432}
.under{display:block;position:absolute;top:100px;width:92px;height:76px}
.card{display:block;position:absolute;top:100px;width:64px;height:48px;padding:10px;border:4px solid #f0d020;border-radius:28px}
#block{left:20px}#image,#uimage{left:140px}#semiblock,#usemiblock{left:260px}#semiimage,#usemiimage{left:380px}
#uimage{background:#2846a0}#usemiblock{background:#78903c}#usemiimage{background:#82468c}
#semiblock,#semiimage{border-color:rgba(240,208,32,.5)}
#largeblock,#ulargeblock{left:20px;top:220px}#largeimage,#ulargeimage{left:140px;top:220px}
#zeroimage,#uzeroimage{left:260px;top:220px}#opaqueimage{left:380px;top:220px;background:#32a050}
#ulargeblock{background:#406e80}#ulargeimage{background:#967814}#uzeroimage{background:#466e32}
#largeblock,#largeimage{border-radius:1000px}#zeroimage{border-color:transparent}
#tail{height:1800px}
</style></head><body>
<div class=under id=uimage></div><div class=under id=usemiblock></div><div class=under id=usemiimage></div>
<div class=under id=ulargeblock></div><div class=under id=ulargeimage></div><div class=under id=uzeroimage></div>
<div class=card id=block></div><a id=transparentlink href=#target><img class=card id=image alt='Outlined thumbnail'></a>
<div class=card id=semiblock></div><img class=card id=semiimage alt='Alpha outlined thumbnail'>
<div class=card id=largeblock></div><img class=card id=largeimage alt='Large radius thumbnail'>
<img class=card id=zeroimage alt='Invisible border thumbnail'><img class=card id=opaqueimage alt='Opaque background control'>
<div id=tail></div><script>var clicks=0;document.getElementById('transparentlink').onclick=function(e){if(!e.isTrusted)throw 'trusted transparent link';e.preventDefault();clicks++;document.title='Transparent link '+clicks;};</script>
</body></html>"#);
    let mut app=fixture.open(640);app.resize(640,720);
    let opaque=std::sync::Arc::new(Bitmap{width:64,height:48,pixels:vec![0xff1464dc;64*48]});
    for name in ["image","semiimage","largeimage","zeroimage","opaqueimage"] {
        app.images.insert(id(&app,name),if name=="semiimage"{std::sync::Arc::new(Bitmap{width:64,height:48,pixels:vec![0x801464dc;64*48]})}else{opaque.clone()});
    }
    app.reflow();
    let blend=|source:u32,destination:u32,alpha:u32| {
        [16,8,0].into_iter().fold(0,|out,shift|out|(((((source>>shift)&255)*alpha+((destination>>shift)&255)*(255-alpha)+127)/255)<<shift))
    };
    let check=|a:&App| {
        let canvas=a.draw();let(mut outer_leaks,mut content_leaks)=(0,0);let mut observed=Vec::new();
        for(name,x,y,backing,is_image,border_alpha)in[
            ("block",20,100,0xc86432,false,255),("image",140,100,0x2846a0,true,255),
            ("semiblock",260,100,0x78903c,false,128),("semiimage",380,100,0x82468c,true,128),
            ("largeblock",20,220,0x406e80,false,255),("largeimage",140,220,0x967814,true,255),
            ("zeroimage",260,220,0x466e32,true,0),("opaqueimage",380,220,0xc86432,true,255)] {
            let r=rect(a,name);assert_eq!((r.x,r.y,r.width,r.height),(x,y,92,76),"{name}");
            let material=if name=="opaqueimage"{0x32a050}else{backing};
            let center=if name=="semiimage"{blend(0x1464dc,backing,128)}else if is_image{0x1464dc}else{backing};
            assert_eq!(pixel(a,&canvas,x+46,y+38),center,"center {name}");
            assert_eq!(pixel(a,&canvas,x+46,y+8),material,"transparent padding {name}");
            assert_eq!(pixel(a,&canvas,x+46,y),blend(0xf0d020,material,border_alpha),"border midpoint {name}");
            assert_eq!(pixel(a,&canvas,x-1,y+38),0xc86432,"outside {name}");
            for(dx,dy)in[(0,0),(91,0),(0,75),(91,75)] {
                let p=pixel(a,&canvas,x+dx,y+dy);observed.push(p);if p!=backing{outer_leaks+=1;}
            }
            if is_image {
                let image=a.page.items.iter().find_map(|item|match item{layout::PaintItem::Image{node,x,y,width,height,..}if *node==id(a,name)=>Some((*x,*y,*width,*height)),_=>None}).unwrap();
                assert_eq!(image,(x+14,y+14,64,48),"image geometry {name}");
                for(dx,dy)in[(0,0),(63,0),(0,47),(63,47)] {
                    let p=pixel(a,&canvas,x+14+dx,y+14+dy);observed.push(p);if p!=material{content_leaks+=1;}
                }
            }
        }
        assert_eq!(a.page.link_node_at(186,138),Some(id(a,"transparentlink")));
        println!("transparent border witness: outer_leaks={outer_leaks} content_leaks={content_leaks} corners={observed:06x?} centers_padding_geometry_links=PASS");
        (canvas,outer_leaks+content_leaks)
    };
    let(original,leaks)=check(&app);let mut times=Vec::new();
    for _ in 0..7 {let start=std::time::Instant::now();let mut last=None;for _ in 0..3{last=Some(std::hint::black_box(app.draw()));}times.push(start.elapsed().as_micros());assert_eq!(last.unwrap().pixels,original.pixels);}
    times.sort_unstable();println!("transparent border witness: median_us_per_3_draws={} batches={times:?}",times[3]);
    for(width,height)in[(600,760),(640,720)] {
        app.resize(width,height);app.set_scroll(30);assert_eq!(app.scroll,30);assert_eq!(check(&app).1,leaks);
        let(x,y)=(186,app.content_top()+138-app.scroll);let(action,hit)=app.primary_anchor_down(x,y,false);assert!(matches!(action,PlatformAction::None));
        let hit=hit.unwrap();assert!(app.anchor_hit_valid(&hit,x,y,false,0));app.pointer_cancel();
        let mouse=crate::scripting::AnchorMouseInput{screen_x:x as f64,screen_y:y as f64,..Default::default()};
        assert!(matches!(app.activate_anchor(hit,x,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));
    }
    assert_eq!(app.document.title,"Transparent link 2");assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);leaks
}

#[test]
fn transparent_border_original_app_observation_pixels_links_scroll_resize_and_draw_cost(){let _=transparent_border_original_app_witness();}

#[test]
fn transparent_border_actual_app_requires_no_outer_or_image_corner_leaks() {
    assert_eq!(transparent_border_original_app_witness(),0,
        "Outlined cards and images must expose their actual backdrop at excluded corners");
}

// Original decoded-image presentation witness, frozen before production edits.
fn calculated_radius_original_app_observation(require_reference_guard: bool) {
    let fixture = Fixture::new(r#"<!doctype html><html><head><style>
html,body{margin:0;padding:0;background:#c86432;font-size:20px}
img{display:block;position:absolute;width:160px;height:64px;border:0;padding:0;object-fit:fill}
#percentage{left:20px;top:80px;border-radius:50%}
#calculated{left:240px;top:80px;border-radius:12px;border-radius:calc(50% + 16px)}
#variable{left:20px;top:180px;--r:calc(25% + 16px);border-radius:12px;border-radius:var(--r)}
#zero-percent{left:240px;top:180px;border-radius:12px;border-radius:calc(0% + 16px)}
#absolute{left:20px;top:280px;border-radius:calc(8px + 8px)}
#relative{left:240px;top:280px;border-radius:calc(.5em + .3rem)}
#negative{left:20px;top:380px;border-radius:12px;border-radius:calc(4px - 8px)}
#literal{left:240px;top:380px;border-radius:16px}
#tail{height:1800px}
</style></head><body>
<img id=percentage alt='Percentage fallback'>
<a id=link href=#target><img id=calculated alt='Calculated percentage card'></a>
<img id=variable alt='Variable percentage card'><img id=zero-percent alt='Typed percentage card'>
<img id=absolute alt='Absolute calculation'><img id=relative alt='Font calculation'>
<img id=negative alt='Nonnegative calculation'><img id=literal alt='Literal radius control'>
<div id=tail></div><script>var clicks=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted card link';e.preventDefault();clicks++;document.title='Calculated card '+clicks;};</script>
</body></html>"#);
    let mut app = fixture.open(640);
    app.resize(640, 720);
    let bitmap = std::sync::Arc::new(Bitmap { width:128, height:64, pixels:vec![0xff1464dc;128*64] });
    for name in ["percentage","calculated","variable","zero-percent","absolute","relative","negative","literal"] {
        app.images.insert(id(&app,name),bitmap.clone());
    }
    app.reflow();
    let check = |a: &App| {
        let canvas=a.draw();
        let mut unavailable_corner_defects=0;
        for (index,name) in ["percentage","calculated","variable","zero-percent","absolute","relative","negative","literal"].into_iter().enumerate() {
            let r=rect(a,name);
            assert_eq!((r.x,r.y,r.width,r.height),(20+220*(index as i32%2),80+100*(index as i32/2),160,64),"{name}");
            assert_eq!(pixel(a,&canvas,r.x+80,r.y+32),0x1464dc,"{name}: original decoded center");
            assert_eq!(pixel(a,&canvas,r.x-1,r.y+32),0xc86432,"{name}: exterior");
            for (x,y) in [(r.x,r.y),(r.x+159,r.y),(r.x,r.y+63),(r.x+159,r.y+63)] {
                let actual=pixel(a,&canvas,x,y);
                match name {
                    "calculated"|"variable"|"zero-percent" => unavailable_corner_defects+=usize::from(actual!=0x1464dc),
                    "absolute"|"relative"|"literal" => assert_eq!(actual,0xc86432,"{name}: supported circular control"),
                    _ => assert_eq!(actual,0x1464dc,"{name}: square control"),
                }
            }
        }
        let reference=rect(a,"literal");
        for name in ["absolute","relative"] {
            let r=rect(a,name);
            for y in 0..64 {for x in 0..160 {
                assert_eq!(pixel(a,&canvas,r.x+x,r.y+y),pixel(a,&canvas,reference.x+x,reference.y+y),"{name}: unchanged absolute/font calculation");
            }}
        }
        assert_eq!(a.page.link_node_at(320,112),Some(id(a,"link")));
        println!("calculated radius witness: unavailable_corner_defects={unavailable_corner_defects} absolute_font_literal_pixels_centers_geometry_links=PASS");
        if require_reference_guard {assert_eq!(unavailable_corner_defects,0,"Unresolved percentage calculations must retain the existing unavailable-radius fallback");}
        canvas
    };
    let original=check(&app);
    let mut times=Vec::new();
    for _ in 0..7 {
        let start=std::time::Instant::now();
        let mut last=None;
        for _ in 0..3 {last=Some(std::hint::black_box(app.draw()));}
        times.push(start.elapsed().as_micros());
        assert_eq!(last.unwrap().pixels,original.pixels);
    }
    times.sort_unstable();
    println!("calculated radius witness: median_us_per_3_draws={} batches={times:?}",times[3]);
    for (width,height) in [(600,760),(640,720)] {
        app.resize(width,height);app.set_scroll(30);assert_eq!(app.scroll,30);let _=check(&app);
        let (x,y)=(320,app.content_top()+112-app.scroll);
        let (action,hit)=app.primary_anchor_down(x,y,false);assert!(matches!(action,PlatformAction::None));
        let hit=hit.unwrap();assert!(app.anchor_hit_valid(&hit,x,y,false,0));app.pointer_cancel();
        let mouse=crate::scripting::AnchorMouseInput{screen_x:x as f64,screen_y:y as f64,..Default::default()};
        assert!(matches!(app.activate_anchor(hit,x,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));
    }
    assert_eq!(app.document.title,"Calculated card 2");
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}

#[test]
fn calculated_radius_original_app_pixels_links_scroll_resize_and_draw_cost() {
    calculated_radius_original_app_observation(false);
}

#[test]
fn calculated_radius_actual_app_requires_reference_guard() {
    calculated_radius_original_app_observation(true);
}

// Original native App comparison, frozen before production edits.
fn computed_axis_original_app_observation(require_equivalent_axes: bool) {
    let fixture = Fixture::new(r#"<!doctype html><html><head><style>
html,body{margin:0;padding:0;background:#c86432;font-size:20px}
img{display:block;position:absolute;width:160px;height:64px;border:0;padding:0;object-fit:fill}
#reference{left:20px;top:80px;border-radius:16px}
#em-pair{left:240px;top:80px;font-size:16px;border-radius:1em / 16px}
#calc-pair{left:20px;top:180px;border-radius:calc(.5em + .3rem) / calc(8px + 8px)}
#rem-pair{left:240px;top:180px;font-size:24px;border-radius:.8rem / 16px}
#longhand{left:20px;top:280px;font-size:16px;border-radius:16px;border-top-left-radius:1em 16px;border-top-right-radius:.8rem 16px;border-bottom-right-radius:calc(8px + 8px) 16px;border-bottom-left-radius:16px calc(4px * 4)}
#variable{left:240px;top:280px;--rx:calc(.5em + .3rem);--ry:16px;border-radius:var(--rx) / var(--ry)}
#unequal{left:20px;top:380px;font-size:16px;border-radius:1em / 8px}
#percentage{left:240px;top:380px;border-radius:calc(0% + 16px) / 16px}
#tail{height:1800px}
</style></head><body>
<img id=reference alt='Literal circular card'>
<a id=link href=#target><img id=em-pair alt='Equivalent font and pixel axes'></a>
<img id=calc-pair alt='Equivalent calculated axes'><img id=rem-pair alt='Equivalent root font and pixel axes'>
<img id=longhand alt='Equivalent corner longhands'><img id=variable alt='Equivalent variable axes'>
<img id=unequal alt='Unsupported unequal axes'><img id=percentage alt='Unsupported percentage axes'>
<div id=tail></div><script>var clicks=0;document.getElementById('link').onclick=function(e){if(!e.isTrusted)throw 'trusted axis card';e.preventDefault();clicks++;document.title='Axis card '+clicks;};</script>
</body></html>"#);
    let mut app=fixture.open(640);
    app.resize(640,720);
    let bitmap=std::sync::Arc::new(Bitmap{width:128,height:64,pixels:vec![0xff1464dc;128*64]});
    for name in ["reference","em-pair","calc-pair","rem-pair","longhand","variable","unequal","percentage"] {
        app.images.insert(id(&app,name),bitmap.clone());
    }
    app.reflow();
    let check=|a: &App| {
        let canvas=a.draw();
        let mut corner_defects=0;
        let mut mismatching_pixels=0;
        for(index,name)in ["reference","em-pair","calc-pair","rem-pair","longhand","variable","unequal","percentage"].into_iter().enumerate() {
            let r=rect(a,name);
            assert_eq!((r.x,r.y,r.width,r.height),(20+220*(index as i32%2),80+100*(index as i32/2),160,64),"{name}");
            assert_eq!(pixel(a,&canvas,r.x+80,r.y+32),0x1464dc,"{name}: decoded center");
            assert_eq!(pixel(a,&canvas,r.x-1,r.y+32),0xc86432,"{name}: exterior");
            for(x,y)in [(r.x,r.y),(r.x+159,r.y),(r.x,r.y+63),(r.x+159,r.y+63)] {
                let actual=pixel(a,&canvas,x,y);
                match name {
                    "reference"=>assert_eq!(actual,0xc86432,"literal circular reference"),
                    "unequal"|"percentage"=>assert_eq!(actual,0x1464dc,"{name}: unchanged unsupported fallback"),
                    _=>corner_defects+=usize::from(actual!=0xc86432),
                }
            }
        }
        let reference=rect(a,"reference");
        for name in ["em-pair","calc-pair","rem-pair","longhand","variable"] {
            let r=rect(a,name);
            for y in 0..64 {for x in 0..160 {
                mismatching_pixels+=usize::from(pixel(a,&canvas,r.x+x,r.y+y)!=pixel(a,&canvas,reference.x+x,reference.y+y));
            }}
        }
        assert_eq!(a.page.link_node_at(320,112),Some(id(a,"link")));
        println!("computed axis witness: corner_defects={corner_defects} mismatching_pixels={mismatching_pixels} controls_centers_geometry_links=PASS");
        if require_equivalent_axes {
            assert_eq!(corner_defects,0,"Equivalent computed axes must retain the supported circular clip");
            assert_eq!(mismatching_pixels,0,"All five complete image regions must match the literal circular reference");
        }
        canvas
    };
    let original=check(&app);
    let mut times=Vec::new();
    for _ in 0..7 {
        let start=std::time::Instant::now();
        let mut last=None;
        for _ in 0..3 {last=Some(std::hint::black_box(app.draw()));}
        times.push(start.elapsed().as_micros());
        assert_eq!(last.unwrap().pixels,original.pixels);
    }
    times.sort_unstable();
    println!("computed axis witness: median_us_per_3_draws={} batches={times:?}",times[3]);
    for(width,height)in [(600,760),(640,720)] {
        app.resize(width,height);app.set_scroll(30);assert_eq!(app.scroll,30);let _=check(&app);
        let(x,y)=(320,app.content_top()+112-app.scroll);
        let(action,hit)=app.primary_anchor_down(x,y,false);assert!(matches!(action,PlatformAction::None));
        let hit=hit.unwrap();assert!(app.anchor_hit_valid(&hit,x,y,false,0));app.pointer_cancel();
        let mouse=crate::scripting::AnchorMouseInput{screen_x:x as f64,screen_y:y as f64,..Default::default()};
        assert!(matches!(app.activate_anchor(hit,x,y,false,mouse).unwrap(),super::anchor::AnchorDefault::Cancelled));
    }
    assert_eq!(app.document.title,"Axis card 2");
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}

#[test]
fn computed_axis_original_app_pixels_links_scroll_resize_and_draw_cost() {
    computed_axis_original_app_observation(false);
}

#[test]
fn computed_axis_actual_app_requires_equivalent_circular_images() {
    computed_axis_original_app_observation(true);
}
