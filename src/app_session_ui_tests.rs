//! Original real-App strip/input controls. These are draft source, not native acceptance.
use super::*;
use super::super::{CloseProgress, Limits};
use crate::app::{App,Focus,PlatformCompletion};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration,Instant};

struct Temp(PathBuf);
impl Temp {
    fn new()->Self{
        let mut bytes=[0u8;8];crate::random::fill(&mut bytes).unwrap();
        let token:String=bytes.iter().map(|b|format!("{b:02x}")).collect();
        // Keep the ordinary absolute input path. Windows canonicalize returns
        // a device-prefixed spelling intentionally refused at file admission.
        let path=std::env::temp_dir().join(format!("chezcat-session-ui-{token}"));assert!(path.is_absolute());fs::create_dir(&path).unwrap();Self(path)
    }
    fn page(&self,name:&str,title:&str)->PathBuf{
        let path=self.0.join(name);
        fs::write(&path,format!("<!doctype html><html><head><title>{title}</title><style>body{{margin:0}}input,button{{display:block}}#spacer{{height:1800px}}</style></head><body><input id=q value=seed><button id=change type=button onclick=\"count++;document.title='{title} '+count;\">Change</button><div id=spacer>Original UI fixture</div><script>var count=0;document.addEventListener('keyup',function(e){{if(e.keyCode==9)document.title='UNEXPECTED TAB UP';}});</script></body></html>")).unwrap();path
    }
}
impl Drop for Temp{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
fn key(code:u32,ctrl:bool,shift:bool,down:bool)->KeyboardInput{
    KeyboardInput{key_code:code,ctrl,shift,down,key:if code==9{"Tab".into()}else{char::from_u32(code).unwrap_or('?').to_string()},..KeyboardInput::default()}
}
fn adopt(app:App,limits:Limits)->Session{match Session::adopt(Box::new(app),limits){Ok(session)=>session,Err((_app,error))=>panic!("{error}")}}
fn setup(app:App)->(Session,SessionUi,WindowId,TabId){
    let mut session=adopt(app,Limits::default());let window=session.window_ids().next().unwrap();let tab=session.active(window).unwrap().unwrap();let mut ui=SessionUi::new();ui.resize(&mut session,window,900,700).unwrap();(session,ui,window,tab)
}
fn open(app:&mut App,path:&PathBuf,title:&str){app.open(path);app.test_wait_for_native_page();assert!(!app.failed,"Fixture admission failed: {}",app.status);assert_eq!(app.document.title,title);}
fn node(app:&App,id:&str)->usize{(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).expect("Fixture id missing after successful admission")}
fn point(session: &mut Session, tab: TabId, id: &'static str) -> (i32, i32) {
    session.with_tab(tab, |app| {
        app.test_wait_for_native_page();
        let node = app.test_page_read(move |doc, _, _| (0..doc.nodes.len()).find(|&n| doc.attr(n, "id") == Some(id))).unwrap();
        let rect = app.input_viewport().unwrap().controls.iter().find(|r| r.node == node).unwrap();
        (rect.x + rect.width / 2, STRIP_HEIGHT + app.content_top() + rect.y - app.scroll + rect.height / 2)
    }).unwrap()
}
fn editor_value(app: &mut App) -> String {
    app.test_page_read(|doc, forms, _| {
        let node = (0..doc.nodes.len()).find(|&n| doc.attr(n, "id") == Some("q")).unwrap();
        forms.controls[&node].value.text().to_owned()
    })
}
fn tap(ui:&mut SessionUi,session:&mut Session,window:WindowId,point:(i32,i32))->Outcome{ui.pointer_down(session,window,point.0,point.1,false).unwrap();ui.pointer_up(session,window,point.0,point.1).unwrap()}
fn settle_close(ui: &mut SessionUi, session: &mut Session, window: WindowId, initial: Outcome) -> Outcome {
    if !session.has_requested_close(window) {
        return initial;
    }
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        session.poll(4).unwrap();
        let progress = session.poll_requested_close(window, true).unwrap();
        match progress {
            CloseProgress::ClosedTab | CloseProgress::ClosedWindow => {
                return ui.finish_requested_close(session, window, progress).unwrap();
            }
            CloseProgress::Pending => {}
            CloseProgress::Prompt(_) | CloseProgress::Idle => panic!("Unprompted close did not complete"),
        }
        assert!(Instant::now() < deadline, "Close preflight did not settle");
        std::thread::sleep(Duration::from_millis(2));
    }
}
fn edit(ui:&mut SessionUi,session:&mut Session,window:WindowId,tab:TabId,text:&str){
    let p=point(session,tab,"q");
    tap(ui,session,window,p);
    session.with_tab(tab,|app|app.test_wait_for_native_page()).unwrap();
    ui.key_event(session,window,key(0x41,true,false,true)).unwrap();
    for ch in text.chars(){
        let input=KeyboardInput{key:ch.to_string(),key_code:ch.to_ascii_uppercase() as u32,down:true,..KeyboardInput::default()};
        ui.key_event(session,window,input.clone()).unwrap();
        let translation=session.with_tab(tab,|app|app.take_native_translation()).unwrap();
        for unit in ch.encode_utf16(&mut [0;2]).iter().copied(){
            if let Some(translation)=&translation{
                session.with_tab(tab,|app|app.native_key_unit(translation.key,unit)).unwrap();
            }else{
                ui.utf16_input(session,window,unit).unwrap();
            }
        }
        ui.key_event(session,window,KeyboardInput{down:false,..input}).unwrap();
    }
    session.with_tab(tab, |app| { app.test_wait_for_native_page(); assert_eq!(editor_value(app), text); }).unwrap();
}
fn control(ui:&SessionUi,session:&Session,window:WindowId,hit:Hit)->(i32,i32){let geometry=ui.geometry(session,window).unwrap();let(_,r)=geometry.controls.iter().find(|(candidate,_)|*candidate==hit).expect("Control is not visible");((r.left+r.right)/2,(r.top+r.bottom)/2)}
fn idle(session:&mut Session){for _ in 0..64{if !session.poll(4).unwrap().more{return;}}panic!("Owned wake queue did not converge");}
fn capture_frame(frame:&Canvas,name:&str){
    if let Some(folder)=std::env::var_os("CHEZCAT_CHROME_SHOTS"){
        use std::io::Write;
        let folder=PathBuf::from(folder);fs::create_dir_all(&folder).unwrap();
        let mut file=std::io::BufWriter::new(fs::File::create(folder.join(name)).unwrap());
        write!(file,"P6\n{} {}\n255\n",frame.width,frame.height).unwrap();
        for pixel in &frame.pixels{file.write_all(&[(pixel>>16)as u8,(pixel>>8)as u8,*pixel as u8]).unwrap();}
    }
}

#[test]
fn session_ui_composites_the_real_app_once_and_readonly_observation_enqueues_no_wake(){
    let temp=Temp::new();let page=temp.page("compose.html","Composite");let mut app=App::new();open(&mut app,&page,"Composite");let(mut session,mut ui,window,tab)=setup(app);
    ui.resize(&mut session,window,900,700).unwrap();edit(&mut ui,&mut session,window,tab,"real rendered input");
    let before=session.observe_tab(tab,|app|{assert_eq!((app.width,app.height),(900,700-STRIP_HEIGHT));(app.raw.clone(),app.script_epoch,app.document.nodes.as_ptr(),app.draw())}).unwrap();idle(&mut session);assert!(!session.mailbox.pending());
    let canvas=ui.frame(&session,window).unwrap();assert_eq!((canvas.width,canvas.height),(900,700));
    assert_eq!(&canvas.pixels[STRIP_HEIGHT as usize*900..],before.3.pixels.as_slice());
    let chrome=session.observe_active(window,|app|app.browser_palette().chrome).unwrap();
    assert!(canvas.pixels[..STRIP_HEIGHT as usize*900].contains(&chrome));
    assert!(ui.title(&session,window).unwrap().contains("Composite"));let _=ui.wants_hand(&session,window,30,16).unwrap();let _=ui.resize_cursor(&session,window,30,16).unwrap();
    assert!(!session.mailbox.pending(),"Read-only draw/title/cursor paths scheduled owner work");
    session.observe_active(window,|app|{assert_eq!(app.raw,before.0);assert_eq!(app.script_epoch,before.1);assert_eq!(app.document.nodes.as_ptr(),before.2);assert_eq!(app.forms.controls[&node(app,"q")].value.text(),"real rendered input");}).unwrap();
}

#[test]
fn session_ui_matching_body_reuses_the_owned_draw_buffer_and_preserves_published_pixels() {
    let strip = STRIP_HEIGHT as usize;
    for (width, rows) in [(1, 1), (80, strip), (900, 646)] {
        let mut published = Canvas::new(width, rows);
        for (i, pixel) in published.pixels.iter_mut().enumerate() { *pixel = i as u32 + 1; }
        let mut draw = published.copy_surface(strip);
        // The strip exists only as spare capacity. Page drawing and clip
        // coordinates must still address the original, immutable surface.
        assert_eq!(draw.pixels.len(), width * rows);
        assert!(draw.pixels.capacity() >= width * (rows + strip));
        assert_ne!(published.pixels.as_ptr(), draw.pixels.as_ptr());
        draw.set_clip(Some(ClipRect::new(0, 0, 1, 1)));
        draw.pixels[0] = 0xabc123;
        let buffer = draw.pixels.as_ptr();
        let mut frame = SessionUi::window_canvas(width as i32, (rows + strip) as i32, Some(draw), 0).unwrap();
        assert_eq!(frame.pixels.as_ptr(), buffer);
        assert_eq!(frame.clip(), ClipRect::new(0, 0, width as i32, (rows + strip) as i32));
        frame.fill_rect(0, 0, width as i32, STRIP_HEIGHT, 0x010203);
        let start = width * strip;
        assert!(frame.pixels[..start].iter().all(|&color| color == 0x010203));
        assert_eq!(published.pixels[0], 1);
        assert_eq!(frame.pixels[start], 0xabc123);
        assert_eq!(&frame.pixels[start + 1..], &published.pixels[1..]);

        // Non-worker App draws do not reserve strip rows.
        let ordinary = published.copy_surface(0);
        let fallback = SessionUi::window_canvas(width as i32, (rows + strip) as i32, Some(ordinary), 0).unwrap();
        assert_eq!(&fallback.pixels[start..], &published.pixels);
    }
    assert!(Canvas::new(2, 2).prepend_rows(usize::MAX).is_none());
    assert!(Canvas::new(1, 1).prepend_rows(crate::paint::MAX_CANVAS_PIXELS).is_none());
}

#[test]
fn session_ui_repeated_paints_reconcile_size_and_tab_changes() {
    let (mut session, mut ui, window, first) = setup(App::new());
    let binding = ui.index(window).unwrap();
    let initial = ui.windows[binding].revision;
    ui.resize(&mut session, window, 900, 700).unwrap();
    assert_eq!(ui.windows[binding].revision, initial);

    // During a size mismatch the copied rows must not bleed into the
    // background to their right or into subsequent rows.
    session.resize_window(window, 460, 310).unwrap();
    let (page, background) = session.observe_tab(first, |app| {
        (app.draw(), app.browser_palette().background & 0xffffff)
    }).unwrap();
    let frame = ui.frame(&session, window).unwrap();
    let top = STRIP_HEIGHT as usize * frame.width;
    for (y, row) in frame.pixels[top..].chunks_exact(frame.width).enumerate() {
        let copied = if y < page.height { page.width } else { 0 };
        if copied != 0 {
            assert_eq!(&row[..copied], &page.pixels[y * page.width..(y + 1) * page.width]);
        }
        assert!(row[copied..].iter().all(|&color| color == background));
    }

    // The client size hasn't changed, but the active App must be restored.
    ui.resize(&mut session, window, 900, 700).unwrap();
    session.observe_tab(first, |app| {
        assert_eq!((app.width, app.height), (900, 700 - STRIP_HEIGHT));
    }).unwrap();
    let second = session.new_tab(window).unwrap();
    ui.resize(&mut session, window, 900, 700).unwrap();
    assert_eq!(ui.windows[binding].active, Some(second));
    assert!(ui.windows[binding].revision > initial);
    let current = ui.frame(&session, window).unwrap();
    let active = session.observe_tab(second, |app| app.draw()).unwrap();
    assert_eq!(&current.pixels[top..], active.pixels.as_slice());
}

#[test]
fn session_ui_new_tab_icon_is_visible_at_normal_and_compact_widths() {
    let (mut session, mut ui, window, _) = setup(App::new());
    for (width, height, name) in [
        (900, 700, "new-tab-wide.ppm"),
        (210, 130, "new-tab-narrow.ppm"),
    ] {
        ui.resize(&mut session, window, width, height).unwrap();
        let geometry = ui.geometry(&session, window).unwrap();
        let (_, rect) = geometry.controls.iter().find(|(hit, _)| *hit == Hit::New).unwrap();
        assert_eq!((rect.right - rect.left, rect.bottom - rect.top), (28, 24));
        let (_, last_tab) = geometry.controls.iter().rfind(|(hit, _)| matches!(hit, Hit::Select(_))).unwrap();
        assert_eq!(rect.left - last_tab.right, 4, "new-tab follows the visible tab group");
        // The tab begins further right when lights hang before it.
        if width == 900 { assert!(rect.right < 300, "one tab keeps its plus nearby"); }
        let frame = ui.frame(&session, window).unwrap();
        let foreground = session.observe_active(window, |app| app.browser_palette().chrome_text).unwrap();
        let mut ink = Vec::new();
        for y in rect.top..rect.bottom {
            for x in rect.left..rect.right {
                let pixel = frame.pixels[y as usize * frame.width + x as usize];
                let distance: u32 = [0, 8, 16].into_iter()
                    .map(|shift| ((pixel >> shift) & 255).abs_diff((foreground >> shift) & 255)).sum();
                if distance < 100 {
                    ink.push((x, y));
                }
            }
        }
        // A full-sized cross is visibly larger than the old five-pixel text
        // glyph, while remaining entirely inside the existing click target.
        let left = ink.iter().map(|p| p.0).min().expect("visible new-tab icon");
        let right = ink.iter().map(|p| p.0).max().unwrap();
        let top = ink.iter().map(|p| p.1).min().unwrap();
        let bottom = ink.iter().map(|p| p.1).max().unwrap();
        assert!(right - left >= 12 && bottom - top >= 12);
        capture_frame(&frame, name);
    }
    let point = control(&ui, &session, window, Hit::New);
    let before = session.tab_count();
    ui.pointer_down(&mut session, window, point.0, point.1, false).unwrap();
    assert_eq!(session.tab_count(), before, "press alone does not create a tab");
    ui.pointer_up(&mut session, window, point.0, point.1).unwrap();
    assert_eq!(session.tab_count(), before + 1);
    session.observe_active(window, |app| assert!(matches!(app.focus, Focus::Address))).unwrap();
    ui.key_event(&mut session, window, key(0x54, true, false, true)).unwrap();
    assert_eq!(session.tab_count(), before + 2, "Ctrl+T retains the same new-tab action");
}

#[test]
fn session_ui_new_tab_follows_tabs_and_refuses_relocated_releases(){
    let(mut session,mut ui,window,one)=setup(App::new());
    session.with_tab(one,|app|app.document.title="First tab".into()).unwrap();
    let original=control(&ui,&session,window,Hit::New);
    ui.pointer_down(&mut session,window,original.0,original.1,false).unwrap();
    let two=session.new_tab(window).unwrap();
    // Membership moved the plus. Releasing the old gesture must neither
    // create a third tab nor activate whichever tab now occupies that point.
    ui.pointer_up(&mut session,window,original.0,original.1).unwrap();
    assert_eq!(session.tab_count(),2);assert_eq!(session.active(window).unwrap(),Some(two));
    ui.refresh(&session,window).unwrap();
    session.with_tab(two,|app|app.document.title="A longer title that needs a compact tab label".into()).unwrap();
    let moved=control(&ui,&session,window,Hit::New);assert!(moved.0>original.0);
    let geometry=ui.geometry(&session,window).unwrap();
    let(_,last)=geometry.controls.iter().rfind(|(hit,_)|matches!(hit,Hit::Select(_))).unwrap();
    let(_,plus)=geometry.controls.iter().find(|(hit,_)|*hit==Hit::New).unwrap();
    assert_eq!(plus.left-last.right,4);
    let gap=((last.right+plus.left)/2,16);
    assert!(SessionUi::hit(&geometry,gap.0,gap.1).is_none());
    tap(&mut ui,&mut session,window,gap);assert_eq!(session.tab_count(),2);
    ui.pointer_down(&mut session,window,moved.0,moved.1,false).unwrap();
    ui.resize(&mut session,window,980,700).unwrap();ui.resize(&mut session,window,900,700).unwrap();
    ui.pointer_up(&mut session,window,moved.0,moved.1).unwrap();assert_eq!(session.tab_count(),2);
    tap(&mut ui,&mut session,window,moved);assert_eq!(session.tab_count(),3);
    session.observe_active(window,|app|assert!(matches!(app.focus,Focus::Address))).unwrap();
    capture_frame(&ui.frame(&session,window).unwrap(),"tabs-three-wide.ppm");
    for _ in 0..3{ui.new_tab(&mut session,window).unwrap();}
    ui.resize(&mut session,window,210,130).unwrap();
    let geometry=ui.geometry(&session,window).unwrap();let active=session.active(window).unwrap().unwrap();
    let tabs:Vec<_>=geometry.controls.iter().filter(|(hit,_)|matches!(hit,Hit::Select(_))).collect();
    let(_,plus)=geometry.controls.iter().find(|(hit,_)|*hit==Hit::New).unwrap();
    assert!(tabs.len()<session.window_tabs(window).unwrap().len());
    assert!(tabs.iter().any(|(hit,_)|*hit==Hit::Select(active)),"overflow retains the newly active tab");
    assert!(tabs.windows(2).all(|pair|pair[1].1.left-pair[0].1.right>=4));
    assert_eq!(plus.left-tabs.last().unwrap().1.right,4);
    assert_eq!(plus.right-plus.left,28);assert!(plus.right<=210);
    capture_frame(&ui.frame(&session,window).unwrap(),"tabs-overflow-narrow.ppm");
}

#[test]
fn session_ui_controls_preserve_original_page_forms_vm_scroll_and_back_history(){
    let temp=Temp::new();let a=temp.page("one.html","One");let b=temp.page("two.html","Two");let later=temp.page("later.html","Later");let mut app=App::new();open(&mut app,&a,"One");let(mut session,mut ui,window,one)=setup(app);
    edit(&mut ui,&mut session,window,one,"edited one");let p=point(&mut session,one,"change");tap(&mut ui,&mut session,window,p);
    let before=session.with_tab(one,|app|{
        app.test_wait_for_native_page();
        app.scroll_by(170);
        app.test_wait_for_native_page();
        assert_eq!(app.document.title,"One 1");
        let identity=app.test_page_read(|doc,_,_|doc.nodes.as_ptr() as usize);
        (app.raw.clone(),app.script_epoch,identity,app.scroll,app.history_controls().len())
    }).unwrap();
    let outcome=ui.key_event(&mut session,window,key(0x54,true,false,true)).unwrap();assert!(outcome.suppress_text);let two=session.active(window).unwrap().unwrap();assert_ne!(one,two);
    session.with_tab(two,|app|{assert!(app.test_page_read(|_,_,page|page.is_none()));assert_eq!(app.history_controls().len(),1);open(app,&b,"Two");}).unwrap();edit(&mut ui,&mut session,window,two,"edited two");let p=point(&mut session,two,"change");tap(&mut ui,&mut session,window,p);
    ui.key_event(&mut session,window,key(9,true,true,true)).unwrap();assert_eq!(session.active(window).unwrap(),Some(one));
    session.with_tab(one,|app|{
        app.test_wait_for_native_page();
        assert_eq!(app.document.title,"One 1");
        assert_eq!(app.raw,before.0);
        assert_eq!(app.script_epoch,before.1);
        assert_eq!(app.test_page_read(|doc,_,_|doc.nodes.as_ptr() as usize),before.2);
        assert_eq!(app.scroll,before.3);
        assert_eq!(app.history_controls().len(),before.4);
        assert_eq!(editor_value(app),"edited one");
    }).unwrap();
    let p=control(&ui,&session,window,Hit::Select(two));tap(&mut ui,&mut session,window,p);assert_eq!(session.active(window).unwrap(),Some(two));
    session.with_tab(two,|app|{app.test_wait_for_native_page();assert_eq!(app.document.title,"Two 1");assert_eq!(editor_value(app),"edited two");let accepted=app.location.clone();open(app,&later,"Later");app.mouse_navigation(false);app.test_wait_for_native_page();assert_eq!(app.location.path,accepted.path);assert_eq!(app.history_controls().len(),3);}).unwrap();
    let p=control(&ui,&session,window,Hit::Close(two));let outcome=tap(&mut ui,&mut session,window,p);settle_close(&mut ui,&mut session,window,outcome);assert_eq!(session.active(window).unwrap(),Some(one));assert!(session.observe_tab(two,|_|()).is_err());assert_eq!(session.tab_count(),1);
    session.observe_active(window,|app|{assert_eq!(app.document.title,"One 1");assert_eq!((app.width,app.height),(900,700-STRIP_HEIGHT));assert_eq!(app.raw,before.0);}).unwrap();
}

#[test]
fn session_ui_translates_page_pointer_and_wheel_once_and_never_sends_strip_to_page(){
    let temp=Temp::new();let page=temp.page("input.html","Input");let mut app=App::new();open(&mut app,&page,"Input");let(mut session,mut ui,window,tab)=setup(app);
    let p=point(&mut session,tab,"change");assert!(ui.wants_hand(&session,window,p.0,p.1).unwrap());tap(&mut ui,&mut session,window,p);session.observe_tab(tab,|app|assert_eq!(app.document.title,"Input 1")).unwrap();
    let before=session.observe_tab(tab,|app|(app.scroll,app.downloads.entries().len(),app.forms.controls[&node(app,"q")].value.text().to_owned())).unwrap();
    ui.wheel_at(&mut session,window,100,16,-120,false,false).unwrap();assert!(!ui.download_at(&mut session,window,100,16).unwrap());assert!(!ui.resize_cursor(&session,window,100,16).unwrap());
    session.observe_tab(tab,|app|{assert_eq!(app.scroll,before.0);assert_eq!(app.downloads.entries().len(),before.1);assert_eq!(app.forms.controls[&node(app,"q")].value.text(),before.2);}).unwrap();
    ui.wheel_at(&mut session,window,300,STRIP_HEIGHT+160,-120,false,false).unwrap();session.observe_tab(tab,|app|assert!(app.scroll>before.0)).unwrap();
    ui.pointer_cancel(&mut session,window).unwrap();ui.pointer_leave(&mut session,window).unwrap();session.observe_tab(tab,|app|assert!(matches!(app.drag,crate::app::Drag::None))).unwrap();
}

#[test]
fn session_ui_press_release_refuses_changed_membership_geometry_and_replaced_owner(){
    let(mut session,mut ui,window,one)=setup(App::new());let two=session.new_tab(window).unwrap();ui.refresh(&session,window).unwrap();
    let p=control(&ui,&session,window,Hit::Close(one));ui.pointer_down(&mut session,window,p.0,p.1,false).unwrap();let three=session.new_tab(window).unwrap();ui.pointer_up(&mut session,window,p.0,p.1).unwrap();assert_eq!(session.tab_count(),3);assert!(session.observe_tab(one,|_|()).is_ok());assert_eq!(session.active(window).unwrap(),Some(three));
    ui.refresh(&session,window).unwrap();let p=control(&ui,&session,window,Hit::Close(two));ui.pointer_down(&mut session,window,p.0,p.1,false).unwrap();ui.resize(&mut session,window,980,700).unwrap();ui.resize(&mut session,window,900,700).unwrap();ui.pointer_up(&mut session,window,p.0,p.1).unwrap();assert_eq!(session.tab_count(),3);
    let p=control(&ui,&session,window,Hit::Close(one));ui.pointer_down(&mut session,window,p.0,p.1,false).unwrap();session.close_tab(one).unwrap();let replacement=session.new_tab(window).unwrap();ui.pointer_up(&mut session,window,p.0,p.1).unwrap();assert_ne!(replacement,one);assert_eq!(session.tab_count(),3);assert!(session.observe_tab(replacement,|_|()).is_ok());
    ui.refresh(&session,window).unwrap();let p=control(&ui,&session,window,Hit::Close(two));ui.pointer_down(&mut session,window,p.0,p.1,false).unwrap();ui.pointer_move(&mut session,window,p.0+8,p.1,true).unwrap();ui.pointer_up(&mut session,window,p.0,p.1).unwrap();assert!(session.observe_tab(two,|_|()).is_ok());
}

#[test]
fn session_ui_overflow_tiny_viewports_and_close_forget_keep_full_typed_windows_bounded(){
    let(mut session,mut ui,window,_)=setup(App::new());for _ in 0..5{ui.new_tab(&mut session,window).unwrap();}ui.resize(&mut session,window,210,130).unwrap();
    let active=session.active(window).unwrap().unwrap();let geometry=ui.geometry(&session,window).unwrap();assert!(geometry.controls.iter().any(|(hit,_)|*hit==Hit::Select(active)));for(_,r)in &geometry.controls{assert!(r.left>=0&&r.right<=210&&r.top>=0&&r.bottom<=130);}
    ui.wheel_at(&mut session,window,10,16,120,false,false).unwrap();let scrolled=ui.geometry(&session,window).unwrap().token.first;assert!(scrolled<geometry.token.first);
    ui.key_event(&mut session,window,key(9,true,true,true)).unwrap();let next=session.active(window).unwrap().unwrap();assert_ne!(next,active);assert!(ui.geometry(&session,window).unwrap().controls.iter().any(|(hit,_)|*hit==Hit::Select(next)));
    ui.resize(&mut session,window,210,16).unwrap();
    assert!(ui.geometry(&session,window).unwrap().controls.iter().all(|(_,r)|r.bottom<=16));
    ui.pointer_down(&mut session,window,100,20,false).unwrap();ui.pointer_up(&mut session,window,100,20).unwrap();assert_eq!(session.active(window).unwrap(),Some(next));
    ui.resize(&mut session,window,210,1).unwrap();assert!(ui.geometry(&session,window).unwrap().controls.is_empty());let canvas=ui.frame(&session,window).unwrap();assert_eq!((canvas.width,canvas.height),(210,1));
    ui.resize(&mut session,window,1,24).unwrap();let canvas=ui.frame(&session,window).unwrap();assert_eq!((canvas.width,canvas.height),(1,24));session.observe_active(window,|app|assert_eq!((app.width,app.height),(1,1))).unwrap();
    ui.resize(&mut session,window,210,130).unwrap();let outcome=ui.key_event(&mut session,window,key(0x4e,true,false,true)).unwrap();let(other,tab)=outcome.opened.unwrap();assert_ne!(window,other);assert_eq!(session.active(other).unwrap(),Some(tab));assert_eq!(ui.windows.len(),2);
    let outcome=ui.close_window(&mut session,other).unwrap();assert_eq!(outcome.closed,Some(other));assert_eq!(ui.windows.len(),1);assert!(ui.frame(&session,other).is_err());
    let outcome=ui.key_event(&mut session,window,key(0x4e,true,false,true)).unwrap();let(reopened,replacement)=outcome.opened.unwrap();assert_ne!(reopened,other);assert_ne!(replacement,tab);assert!(ui.pointer_down(&mut session,other,5,16,false).is_err());assert_eq!(ui.windows.len(),2);
}

#[test]
fn session_ui_shortcut_keyup_is_not_delivered_to_the_new_page_owner(){
    let temp=Temp::new();let a=temp.page("key-one.html","Key one");let b=temp.page("key-two.html","Key two");let mut app=App::new();open(&mut app,&a,"Key one");let(mut session,mut ui,window,one)=setup(app);ui.new_tab(&mut session,window).unwrap();let two=session.active(window).unwrap().unwrap();session.with_tab(two,|app|open(app,&b,"Key two")).unwrap();
    ui.key_event(&mut session,window,key(9,true,false,true)).unwrap();assert_eq!(session.active(window).unwrap(),Some(one));ui.pointer_cancel(&mut session,window).unwrap();let outcome=ui.key_event(&mut session,window,key(9,false,false,false)).unwrap();assert!(outcome.suppress_text);session.observe_tab(one,|app|assert_eq!(app.document.title,"Key one")).unwrap();
    ui.key_event(&mut session,window,key(9,true,false,true)).unwrap();ui.key_event(&mut session,window,key(9,false,false,false)).unwrap();session.observe_tab(two,|app|assert_eq!(app.document.title,"Key two")).unwrap();
}

#[test]
fn session_ui_picker_input_cancel_allows_unchanged_request_but_logical_window_change_refuses(){
    let(mut session,mut ui,window,tab)=setup(App::new());ui.key_event(&mut session,window,key(0x4c,true,false,true)).unwrap();let request=ui.key_event(&mut session,window,key(0x56,true,false,true)).unwrap().request.unwrap();assert_eq!((request.window,request.tab),(window,tab));
    // WM_KILLFOCUS from an owned picker cancels input capture, not logical editor authority.
    ui.pointer_cancel(&mut session,window).unwrap();assert!(session.with_tab(tab,|app|app.complete_platform_request(request.request,PlatformCompletion::Paste("unchanged picker completion".into()))).unwrap());
    session.observe_tab(tab,|app|assert_eq!(app.address.text(),"unchanged picker completion")).unwrap();
    let request=ui.key_event(&mut session,window,key(0x56,true,false,true)).unwrap().request.unwrap();let(other,_)=session.new_window(500,400).unwrap();ui.resize(&mut session,other,500,432).unwrap();ui.activate_window(&mut session,other).unwrap();ui.activate_window(&mut session,window).unwrap();
    assert!(!session.with_tab(tab,|app|app.complete_platform_request(request.request,PlatformCompletion::Paste("refused".into()))).unwrap());session.observe_tab(tab,|app|assert_eq!(app.address.text(),"unchanged picker completion")).unwrap();
}

#[test]
fn session_core_direct_switch_invalidates_platform_request_even_after_switching_back(){
    let mut session=adopt(App::new(),Limits::default());let window=session.window_ids().next().unwrap();let one=session.active(window).unwrap().unwrap();
    let request=session.with_tab(one,|app|{app.key(0x4c,true,false,false);let action=app.key(0x56,true,false,false);app.platform_request(action)}).unwrap();let before=session.observe_tab(one,|app|app.address.text().to_owned()).unwrap();
    let two=session.new_tab(window).unwrap();session.switch_tab(window,one).unwrap();assert!(!session.with_tab(one,|app|app.complete_platform_request(request,PlatformCompletion::Paste("refused".into()))).unwrap());session.observe_tab(one,|app|assert_eq!(app.address.text(),before)).unwrap();
    let request=session.with_tab(one,|app|{let action=app.key(0x56,true,false,false);app.platform_request(action)}).unwrap();session.switch_tab(window,two).unwrap();session.switch_tab(window,one).unwrap();assert!(!session.with_tab(one,|app|app.complete_platform_request(request,PlatformCompletion::Paste("also refused".into()))).unwrap());
    let request=session.with_tab(one,|app|{let action=app.key(0x56,true,false,false);app.platform_request(action)}).unwrap();session.close_tab(one).unwrap();let replacement=session.new_tab(window).unwrap();assert_ne!(one,replacement);assert!(session.with_tab(one,|app|app.complete_platform_request(request,PlatformCompletion::Paste("wrong owner".into()))).is_err());
}

#[test]
fn session_ui_last_close_reports_typed_window_and_defers_history_to_final_shutdown(){
    let temp=Temp::new();let page=temp.page("history.html","History UI");let file=temp.0.join("history.txt");let mut store=crate::history::Store::open(file.clone()).unwrap();store.configure(crate::history::Policy{enabled:true,retention_days:None,clear_on_exit:true},crate::history::now()).unwrap();let mut app=App::new();app.attach_browsing_history(store);open(&mut app,&page,"History UI");let(mut session,mut ui,window,one)=setup(app);
    ui.new_tab(&mut session,window).unwrap();let two=session.active(window).unwrap().unwrap();session.with_tab(two,|app|open(app,&page,"History UI")).unwrap();let before=fs::read(&file).unwrap();let outcome=ui.close_tab(&mut session,window,one).unwrap();let outcome=settle_close(&mut ui,&mut session,window,outcome);assert_eq!(outcome.closed,None);assert_eq!(fs::read(&file).unwrap(),before);
    let outcome=ui.key_event(&mut session,window,key(0x57,true,false,true)).unwrap();let outcome=settle_close(&mut ui,&mut session,window,outcome);assert_eq!(outcome.closed,Some(window));assert_eq!(session.window_count(),0);assert_eq!(session.tab_count(),0);assert!(ui.windows.is_empty());assert_eq!(fs::read(&file).unwrap(),before);assert!(session.observe_tab(two,|_|()).is_err());
    let done=session.shutdown(crate::history::now()).unwrap();assert_eq!(done.history_removed,2);assert!(crate::history::Store::open(file).unwrap().data().entries.is_empty());assert_eq!(session.shutdown(crate::history::now()).unwrap().history_removed,0);
}


struct HeldState {requests:Vec<String>,released:bool,finished:bool}
struct HeldSite {
    address:std::net::SocketAddr,state:std::sync::Arc<(std::sync::Mutex<HeldState>,std::sync::Condvar)>,
    stop:std::sync::Arc<std::sync::atomic::AtomicBool>,thread:Option<std::thread::JoinHandle<()>>,
}
impl HeldSite {
    fn new()->Self{
        use std::io::{Read,Write};use std::sync::{Arc,Mutex,Condvar};use std::sync::atomic::{AtomicBool,Ordering};
        let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();listener.set_nonblocking(true).unwrap();let address=listener.local_addr().unwrap();
        let state=Arc::new((Mutex::new(HeldState{requests:Vec::new(),released:false,finished:false}),Condvar::new()));let stop=Arc::new(AtomicBool::new(false));let(shared,stopped)=(state.clone(),stop.clone());
        let thread=std::thread::spawn(move||{let mut peers=Vec::new();while !stopped.load(Ordering::Relaxed){match listener.accept(){Ok((mut stream,_))=>{let shared=shared.clone();peers.push(std::thread::spawn(move||{
            // Windows gives an accepted socket the non-blocking mode of its listener.
            stream.set_nonblocking(false).unwrap();stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();stream.set_write_timeout(Some(Duration::from_secs(10))).unwrap();let mut request=Vec::new();let mut byte=[0u8;1];while !request.ends_with(b"\r\n\r\n"){if request.len()>8192||stream.read_exact(&mut byte).is_err(){return;}request.push(byte[0]);}
            let text=String::from_utf8_lossy(&request);let path=text.lines().next().and_then(|line|line.split_whitespace().nth(1)).unwrap_or("/").to_owned();shared.0.lock().unwrap().requests.push(path.clone());shared.1.notify_all();
            let(mime,body)=match path.as_str(){"/owner"=>("text/html","<!doctype html><title>Held UI owner</title><body>Owner<script>var s=document.createElement('script');s.src='/late.js';document.body.appendChild(s);</script>"),"/late.js"=>("text/javascript","document.title='LATE';location.href='/escaped';"),_=>("text/plain","Unexpected route")};
            let header=format!("HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\nContent-Security-Policy: default-src 'self'; script-src 'self' 'unsafe-inline'\r\n\r\n",body.len());let _=stream.write_all(header.as_bytes());
            if path=="/late.js"{let guard=shared.0.lock().unwrap();let _guard=shared.1.wait_while(guard,|state|!state.released).unwrap();}
            let _=stream.write_all(body.as_bytes());if path=="/late.js"{shared.0.lock().unwrap().finished=true;shared.1.notify_all();}
        }));},Err(error)if error.kind()==std::io::ErrorKind::WouldBlock=>std::thread::sleep(Duration::from_millis(1)),Err(error)=>panic!("{error}")}}for peer in peers{peer.join().unwrap();}});
        Self{address,state,stop,thread:Some(thread)}
    }
    fn seen(&self,path:&str)->bool{self.state.0.lock().unwrap().requests.iter().any(|value|value==path)}
    fn release(&self){self.state.0.lock().unwrap().released=true;self.state.1.notify_all();}
}
impl Drop for HeldSite{fn drop(&mut self){self.release();self.stop.store(true,std::sync::atomic::Ordering::Relaxed);if let Some(thread)=self.thread.take(){thread.join().unwrap();}}}

#[test]
fn session_ui_close_control_consumes_held_page_and_stale_wake_without_changing_survivor(){
    let temp=Temp::new();let page=temp.page("survivor.html","UI survivor");let mut app=App::new();open(&mut app,&page,"UI survivor");let(mut session,mut ui,window,alive)=setup(app);edit(&mut ui,&mut session,window,alive,"surviving editor");let p=point(&mut session,alive,"change");tap(&mut ui,&mut session,window,p);
    ui.new_tab(&mut session,window).unwrap();let closing=session.active(window).unwrap().unwrap();let site=HeldSite::new();session.with_tab(closing,|app|app.open_address(&format!("http://{}/owner",site.address))).unwrap();
    let deadline=Instant::now()+Duration::from_secs(8);while !site.seen("/late.js"){assert!(Instant::now()<deadline,"Held UI fixture never requested its external script");session.poll(4).unwrap();std::thread::sleep(Duration::from_millis(2));}
    session.observe_tab(closing,|app|assert_eq!(app.document.title,"Held UI owner")).unwrap();assert!(!site.state.0.lock().unwrap().finished,"Fixture was released before close");
    let before=session.observe_tab(alive,|app|(app.raw.clone(),app.script_epoch,app.document.nodes.as_ptr(),app.history.len())).unwrap();let wake=session.tab_wake(closing).unwrap();let p=control(&ui,&session,window,Hit::Close(closing));let outcome=tap(&mut ui,&mut session,window,p);settle_close(&mut ui,&mut session,window,outcome);assert!(session.observe_tab(closing,|_|()).is_err());assert_eq!(session.active(window).unwrap(),Some(alive));site.release();wake();
    let deadline=Instant::now()+Duration::from_secs(8);while !site.state.0.lock().unwrap().finished{assert!(Instant::now()<deadline,"Released response did not reach terminal write attempt");session.poll(4).unwrap();std::thread::sleep(Duration::from_millis(2));}idle(&mut session);assert!(!site.seen("/escaped"),"Consumed UI page performed late navigation");
    session.observe_tab(alive,|app|{assert_eq!(app.document.title,"UI survivor 1");assert_eq!(app.forms.controls[&node(app,"q")].value.text(),"surviving editor");assert_eq!(app.raw,before.0);assert_eq!(app.script_epoch,before.1);assert_eq!(app.document.nodes.as_ptr(),before.2);assert_eq!(app.history.len(),before.3);}).unwrap();
    ui.new_tab(&mut session,window).unwrap();let replacement=session.active(window).unwrap().unwrap();assert_ne!(replacement,closing);assert_ne!(session.observe_tab(replacement,|app|app.document.title.clone()).unwrap(),"LATE");
}

fn set_theme(session:&mut Session,tab:TabId,id:u16,artwork:bool,level:u8){
    session.with_tab(tab,|app|{
        let mut data=app.profile.data().clone();
        data.settings.theme_id=id;data.settings.theme_decorations=artwork;data.settings.theme_light_level=level;
        app.profile.save(data).unwrap();
    }).unwrap();
}
fn tabs_of(geometry:&Geometry)->Vec<ClipRect>{geometry.controls.iter().filter(|(hit,_)|matches!(hit,Hit::Select(_))).map(|(_,rect)|*rect).collect()}
fn relative_luminance(color:u32)->f64{
    let channel=|shift:u32|{let value=f64::from((color>>shift)&255)/255.0;if value<=0.04045{value/12.92}else{((value+0.055)/1.055).powf(2.4)}};
    0.2126*channel(16)+0.7152*channel(8)+0.0722*channel(0)
}
fn contrast(a:u32,b:u32)->f64{let(a,b)=(relative_luminance(a),relative_luminance(b));(a.max(b)+0.05)/(a.min(b)+0.05)}

#[test]
fn string_lights_hang_beside_and_between_tabs_and_never_reach_a_control(){
    let(mut session,mut ui,window,first)=setup(App::new());
    let mut tabs=1;
    for(width,count,name)in[(1100,1,"lights-one-tab.ppm"),(1100,3,"lights-three-tabs.ppm"),(640,3,"lights-narrow.ppm"),(1100,8,"lights-eight-tabs.ppm"),(1100,12,"lights-crowded.ppm"),(210,12,"lights-tiny.ppm")]{
        while tabs<count{session.new_tab(window).unwrap();tabs+=1;}
        session.switch_tab(window,first).unwrap();
        ui.resize(&mut session,window,width,300).unwrap();ui.refresh(&session,window).unwrap();
        let geometry=ui.geometry(&session,window).unwrap();
        let(colors,level)=SessionUi::lights(&session,window);
        assert!(!colors.is_empty(),"the default theme has lights");
        let strand=SessionUi::strand(&geometry,colors,level).unwrap().unwrap();
        let spans=strand.spans();
        for(left,right,_)in spans.iter().filter(|(_,_,hidden)|!hidden){
            for(hit,rect)in &geometry.controls{
                assert!(*right<=rect.left||*left>=rect.right,"{name}: a bulb at {left}..{right} reaches {hit:?} at {}..{}",rect.left,rect.right);
            }
        }
        let rects=tabs_of(&geometry);
        // A bulb behind a tab is never drawn; its place is inside the tab.
        for(left,right,_)in spans.iter().filter(|(_,_,hidden)|*hidden){
            assert!(rects.iter().any(|rect|rect.left<=*left&&*right<=rect.right),"{name}: hidden bulb at {left}..{right} is not behind a tab");
        }
        let between=|from:i32,to:i32|spans.iter().any(|(left,right,hidden)|!hidden&&from<=*left&&*right<=to);
        if geometry.token.lit{
            assert_eq!(rects[0].left,LIT_LEAD,"{name}");
            assert!(between(0,rects[0].left),"{name}: no bulb before the first tab");
            for pair in rects.windows(2){
                assert_eq!(pair[1].left-pair[0].right,LIT_TAB_GAP,"{name}");
                assert!(between(pair[0].right,pair[1].left),"{name}: no bulb between two tabs");
            }
            assert!(rects.iter().all(|rect|rect.right-rect.left>=LIT_MIN_TAB),"{name}");
        }else{
            assert_eq!(rects[0].left,STRIP_PADDING,"{name}: a crowded strip keeps the close spacing");
            for pair in rects.windows(2){assert_eq!(pair[1].left-pair[0].right,TAB_GAP,"{name}");}
        }
        assert_eq!(geometry.token.lit,count<=8&&width>=640,"{name}");
        capture_frame(&ui.frame(&session,window).unwrap(),name);
    }
}

#[test]
fn string_lights_follow_the_theme_the_artwork_switch_and_the_dimmer(){
    let(mut session,mut ui,window,first)=setup(App::new());
    for _ in 0..2{session.new_tab(window).unwrap();}
    session.switch_tab(window,first).unwrap();
    ui.resize(&mut session,window,1100,300).unwrap();ui.refresh(&session,window).unwrap();
    let standard=crate::themes::LIGHT_LEVEL_DEFAULT;
    let lit=ui.frame(&session,window).unwrap();
    assert!(ui.geometry(&session,window).unwrap().token.lit);
    // The dimmer changes pixels of the strip only, and changes some.
    for level in [0,crate::themes::LIGHT_LEVEL_MAX]{
        set_theme(&mut session,first,crate::themes::DEFAULT_ID,true,level);
        let frame=ui.frame(&session,window).unwrap();
        let changed:Vec<usize>=(0..frame.pixels.len()).filter(|index|frame.pixels[*index]!=lit.pixels[*index]).collect();
        assert!(!changed.is_empty(),"level {level} looks like the standard level");
        assert!(changed.iter().all(|index|((index/frame.width)as i32)<STRIP_HEIGHT),"level {level} changed a pixel below the strip");
        capture_frame(&frame,&format!("lights-level-{level}.ppm"));
    }
    // With the artwork off, and in a theme without lights, the strip is plain
    // and the tabs keep the close spacing.
    for(theme,artwork)in[(crate::themes::DEFAULT_ID,false),(1,true)]{
        set_theme(&mut session,first,theme,artwork,standard);
        ui.refresh(&session,window).unwrap();
        let geometry=ui.geometry(&session,window).unwrap();
        assert!(!geometry.token.lit);
        assert_eq!(tabs_of(&geometry)[0].left,STRIP_PADDING);
        assert!(SessionUi::strand(&geometry,SessionUi::lights(&session,window).0,standard).unwrap().is_none());
        let frame=ui.frame(&session,window).unwrap();
        let chrome=session.observe_active(window,|app|app.browser_palette().chrome).unwrap();
        assert!((0..frame.width).all(|x|frame.pixels[x]==chrome),"theme {theme}: the top row of a plain strip is the chrome color");
        capture_frame(&frame,&format!("lights-off-theme-{theme}.ppm"));
    }
}

#[test]
fn string_lights_keep_every_tab_label_readable_in_each_theme_that_has_them(){
    let(mut session,mut ui,window,first)=setup(App::new());
    let mut all=vec![first];
    for _ in 0..3{all.push(session.new_tab(window).unwrap());}
    // A title of one space leaves the label area free of glyphs, so every
    // pixel of it is the surface that a label would stand on.
    for tab in &all{session.with_tab(*tab,|app|app.document.title=" ".into()).unwrap();}
    session.switch_tab(window,first).unwrap();
    ui.resize(&mut session,window,1100,300).unwrap();
    let mut seen=0;
    for theme in crate::themes::ALL.iter().filter(|theme|!theme.decoration.lights.colors().is_empty()){
        seen+=1;
        for level in [crate::themes::LIGHT_LEVEL_DEFAULT,crate::themes::LIGHT_LEVEL_MAX]{
            set_theme(&mut session,first,theme.id,true,level);
            ui.refresh(&session,window).unwrap();
            let geometry=ui.geometry(&session,window).unwrap();
            assert!(geometry.token.lit);
            let frame=ui.frame(&session,window).unwrap();
            for(hit,rect)in &geometry.controls{
                let Hit::Select(tab)=hit else{continue;};
                let text=if geometry.token.active==Some(*tab){theme.palette.chrome_text}else{theme.palette.chrome_muted};
                let plain=if geometry.token.active==Some(*tab){theme.palette.chrome_hover}else{theme.palette.chrome};
                let mut least=f64::MAX;
                // The label starts ten pixels in and ends before the close box.
                for y in rect.top+3..rect.bottom-1{for x in rect.left+10..rect.right-28{
                    least=least.min(contrast(text,frame.pixels[y as usize*frame.width+x as usize]));
                }}
                let unlit=contrast(text,plain);
                assert!(least>=4.5||least>=unlit-0.05,"theme {} level {level}: label contrast {least:.2} under the lights, {unlit:.2} without",theme.id);
            }
            if level==crate::themes::LIGHT_LEVEL_DEFAULT{capture_frame(&frame,&format!("lights-theme-{}.ppm",theme.id));}
        }
    }
    assert_eq!(seen,6,"themes with string lights");
}

#[test]
fn string_lights_are_painted_once_and_again_when_the_strip_changes(){
    let(mut session,mut ui,window,first)=setup(App::new());
    ui.resize(&mut session,window,1100,300).unwrap();ui.refresh(&session,window).unwrap();
    let painted=|ui:&SessionUi|ui.windows[0].art.borrow().as_ref().map(|art|art.pixels.as_ptr());
    assert!(painted(&ui).is_none());
    let wide=ui.frame(&session,window).unwrap();
    let kept=painted(&ui).expect("the strand is kept after the first frame");
    assert_eq!(ui.frame(&session,window).unwrap().pixels,wide.pixels);
    assert_eq!(painted(&ui),Some(kept),"an unchanged strip reuses the painted strand");
    // A new tab moves the bulbs, and another width moves the tabs.
    session.new_tab(window).unwrap();session.switch_tab(window,first).unwrap();ui.refresh(&session,window).unwrap();
    let two=ui.frame(&session,window).unwrap();
    assert_ne!(two.pixels[..1100*STRIP_HEIGHT as usize],wide.pixels[..1100*STRIP_HEIGHT as usize]);
    ui.resize(&mut session,window,900,300).unwrap();
    let narrow=ui.frame(&session,window).unwrap();
    assert_eq!(narrow.width,900);
    ui.resize(&mut session,window,1100,300).unwrap();
    assert_eq!(ui.frame(&session,window).unwrap().pixels,two.pixels,"the strand follows the strip back");
    // A plain strip leaves no strand behind in the frame.
    set_theme(&mut session,first,1,true,crate::themes::LIGHT_LEVEL_DEFAULT);
    let plain=ui.frame(&session,window).unwrap();
    let chrome=session.observe_active(window,|app|app.browser_palette().chrome).unwrap();
    assert!((0..plain.width).all(|x|plain.pixels[x]==chrome));
}
