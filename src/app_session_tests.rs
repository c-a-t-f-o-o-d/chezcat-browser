//! Original real App ownership controls; no native window/tab-strip acceptance.
use super::*;
use std::fs;
use std::io::{Read,Write};
use std::net::{TcpListener,SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool,Ordering};
use std::sync::{mpsc,Condvar};
use std::thread;

struct Temp(PathBuf);
impl Temp {
    fn new()->Self{
        let mut bytes=[0u8;8];crate::random::fill(&mut bytes).unwrap();
        let token:String=bytes.iter().map(|b|format!("{b:02x}")).collect();
        let path=std::env::temp_dir().join(format!("chezcat-session-core-{token}"));fs::create_dir(&path).unwrap();
        // Exercise a genuine filesystem alias when short names are available.
        // Keep input free of device prefixes; the browser canonicalizes it.
        #[cfg(windows)]
        let path={
            use std::os::windows::ffi::{OsStrExt,OsStringExt};
            #[link(name="kernel32")]
            unsafe extern "system" {fn GetShortPathNameW(long:*const u16,short:*mut u16,size:u32)->u32;}
            let units:Vec<u16>=path.as_os_str().encode_wide().chain(Some(0)).collect();
            let mut short=vec![0u16;32768];
            let size=unsafe{GetShortPathNameW(units.as_ptr(),short.as_mut_ptr(),short.len() as u32)} as usize;
            if size>0 && size<short.len(){PathBuf::from(std::ffi::OsString::from_wide(&short[..size]))}else{path}
        };
        Self(path)
    }
    fn page(&self,name:&str,title:&str)->PathBuf{
        let path=self.0.join(name);fs::write(&path,format!("<!doctype html><html><head><title>{title}</title><style>body{{margin:0}}input,button{{display:block}}#spacer{{height:1800px}}</style></head><body><input id=q value=seed><button id=change type=button onclick=\"count++;document.title='{title} '+count;\">Change</button><p id=out>Actual original page</p><div id=spacer>Scroll</div><script>var count=0;</script></body></html>")).unwrap();path
    }
}
impl Drop for Temp {
    fn drop(&mut self){if let Ok(metadata)=fs::metadata(self.0.join("history.txt")){if metadata.permissions().readonly(){let mut permissions=metadata.permissions();permissions.set_readonly(false);let _=fs::set_permissions(self.0.join("history.txt"),permissions);}}let _=fs::remove_dir_all(&self.0);}
}
fn adopt(app:App,limits:Limits)->Session{match Session::adopt(Box::new(app),limits){Ok(session)=>session,Err((_app,error))=>panic!("{error}")}}
fn first(session:&Session)->(WindowId,TabId){let window=session.window_ids().next().unwrap();(window,session.active(window).unwrap().unwrap())}
fn node(doc:&crate::html::Document,name:&str)->usize{(0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some(name)).unwrap()}
fn control_value(app:&mut App)->String{
    app.test_page_read(|doc,forms,_|forms.controls[&node(doc,"q")].value.text().to_owned())
}
fn nodes_identity(app:&mut App)->usize{app.test_page_read(|doc,_,_|doc.nodes.as_ptr() as usize)}
fn point(app:&mut App,name:&'static str)->(i32,i32){
    app.test_wait_for_native_page();
    let node=app.test_page_read(move |doc,_,_|node(doc,name));
    let controls=app.native_page_frame().map_or(&app.page.controls,|f|&f.viewport.controls);
    let rect=controls.iter().find(|rect|rect.node==node).unwrap();
    (rect.x+rect.width/2,app.content_top()+rect.y-app.scroll+rect.height/2)
}
fn edit(app:&mut App,text:&str){
    let(x,y)=point(app,"q");
    assert!(!app.failed,"Fixture page failed: {}",app.status);
    app.pointer_down(x,y,false);
    app.pointer_up(x,y);
    app.test_wait_for_native_page();
    if app.native_page_active(){
        let (focus,expected)=app.test_page_read(|doc,_,_|(doc.native_focus.get(),node(doc,"q")));
        assert_eq!(focus,Some(expected),"Pointer must focus the authored editor before paste");
    }
    app.key(0x41,true,false,false);
    if app.native_page_active(){
        app.key(0x56,true,false,false);
        let deadline=Instant::now()+Duration::from_secs(12);
        let request=loop {
            app.poll_load();
            if let Some(request)=app.take_worker_clipboard_request(){break request;}
            assert!(Instant::now()<deadline,"The focused page editor requested paste");
            thread::sleep(Duration::from_millis(1));
        };
        assert!(app.complete_platform_request(request,PlatformCompletion::Paste(text.into())));
        app.test_wait_for_native_page();
    }else{app.paste(text);}
    assert_eq!(control_value(app),text);
}
fn tap(app:&mut App,name:&'static str){let(x,y)=point(app,name);app.pointer_down(x,y,false);app.pointer_up(x,y);app.test_wait_for_native_page();}
fn until(session:&mut Session,mut ready:impl FnMut(&mut Session)->bool){let deadline=Instant::now()+Duration::from_secs(15);while !ready(session){session.poll(4).unwrap();assert!(Instant::now()<deadline,"Real session ownership fixture timed out.");thread::sleep(Duration::from_millis(2));}}
fn received()->crate::http::Response{crate::http::Response{document_timing:None, kind: crate::http::ResponseKind::Basic, hops: Vec::new(),redirected:false,url:crate::url::parse("https://download.invalid/session.bin").unwrap().0,fragment:None,status:200,status_text:"OK".into(),encoded_body_bytes:b"browser download".len(),protocol:Some("TLS 1.3"),request_is_post:true,cookie_same_site:false,headers:vec![("content-disposition".into(),"attachment; filename=session.bin".into())],body:b"browser download".to_vec(),events:Vec::new()}}

#[test]
fn session_core_document_visibility_routes_ordered_tasks_to_inline_and_native_owners() {
    let temp = Temp::new();
    let fixture = temp.0.join("visibility.html");
    fs::write(&fixture, r#"<!doctype html><title>Fixture</title><body><script>
        var trace = document.visibilityState;
        var descriptor = Object.getOwnPropertyDescriptor(Document.prototype, 'visibilityState');
        var hidden = Object.getOwnPropertyDescriptor(Document.prototype, 'hidden');
        if (descriptor.set !== undefined || hidden.set !== undefined ||
            descriptor.get.call(document) !== trace || hidden.get.call(document) !== (trace === 'hidden'))
            throw Error('visibility accessors');
        var inert = document.implementation.createHTMLDocument('inert');
        if (!inert.hidden || inert.visibilityState !== 'hidden') throw Error('inert visibility');
        try { descriptor.get.call(document.body); throw Error('receiver accepted'); }
        catch (error) { if (!(error instanceof TypeError)) throw error; }
        document.title = trace;
        document.onvisibilitychange = function(event) {
            if (!event.isTrusted || !event.bubbles || event.cancelable || event.target !== document ||
                this !== document || event.currentTarget !== document ||
                document.hidden !== (document.visibilityState === 'hidden'))
                throw Error('wrong visibility event');
            trace += '|' + document.visibilityState;
            queueMicrotask(function() { trace += '*'; });
        };
        window.addEventListener('visibilitychange', function(event) {
            if (event.target !== document || event.currentTarget !== window)
                throw Error('wrong propagation');
            queueMicrotask(function() { document.title = trace; });
        });
    </script></body>"#).unwrap();
    let mut app = App::new();
    app.open(&fixture);
    assert_eq!(app.document.title, "visible");
    let mut session = adopt(app, Limits::default());
    let (window, inline) = first(&session);
    let native = session.new_tab(window).unwrap();
    session.set_window_minimized(window, true).unwrap();
    session.with_tab(native, |app| app.open(&fixture)).unwrap();
    let title_is = |session: &Session, tab, title| {
        session.observe_tab(tab, |app| app.document.title == title).unwrap()
    };
    until(&mut session, |session| {
        title_is(session, inline, "visible|hidden*") && title_is(session, native, "hidden")
    });

    // The worker must deliver both edges even when native notifications arrive
    // before a single poll. Repeated host observations add no task.
    session.set_window_minimized(window, false).unwrap();
    session.set_window_minimized(window, true).unwrap();
    session.set_window_minimized(window, true).unwrap();
    let (other, other_tab) = session.new_window(600, 400).unwrap();
    assert!(session.switch_tab(window, other_tab).is_err());
    assert_eq!(session.active(other).unwrap(), Some(other_tab));
    until(&mut session, |session| title_is(session, native, "hidden|visible*|hidden*"));

    session.switch_tab(window, inline).unwrap();
    session.set_window_minimized(window, false).unwrap();
    until(&mut session, |session| title_is(session, inline, "visible|hidden*|visible*"));
    assert!(title_is(&session, native, "hidden|visible*|hidden*"));
    session.close_tab(inline).unwrap();
    until(&mut session, |session| title_is(session, native, "hidden|visible*|hidden*|visible*"));
}

#[test]
fn session_core_real_tabs_keep_independent_forms_vm_source_scroll_and_back_history(){
    let temp=Temp::new();let a=temp.page("a.html","A");let b=temp.page("b.html","B");let later=temp.page("later.html","Later");
    let mut initial=App::new();initial.open(&a);edit(&mut initial,"edited A");tap(&mut initial,"change");initial.scroll_by(170);
    let a_location=initial.location.clone();let raw=initial.raw.clone();let epoch=initial.script_epoch;let nodes=nodes_identity(&mut initial);let scroll=initial.scroll;
    let mut session=adopt(initial,Limits::default());let(window,one)=first(&session);let two=session.new_tab(window).unwrap();
    let b_location=session.with_tab(two,|app|{assert!(app.test_page_read(|_,_,page|page.is_none()));assert_eq!(app.history_controls().len(),1);app.open(&b);edit(app,"edited B");tap(app,"change");app.location.clone()}).unwrap();
    session.switch_tab(window,one).unwrap();session.with_active(window,|app|{assert_eq!(app.raw,raw);assert_eq!(app.script_epoch,epoch);assert_eq!(nodes_identity(app),nodes);assert_eq!(app.scroll,scroll);assert_eq!(app.document.title,"A 1");assert_eq!(control_value(app),"edited A");}).unwrap();
    session.switch_tab(window,two).unwrap();session.with_active(window,|app|{assert_eq!(app.document.title,"B 1");assert_eq!(control_value(app),"edited B");app.open(&later);app.test_wait_for_native_page();app.mouse_navigation(false);app.test_wait_for_native_page();assert_eq!(app.location,b_location);assert_eq!(app.history_controls().len(),3);}).unwrap();
    session.switch_tab(window,one).unwrap();session.with_active(window,|app|{assert_eq!(app.document.title,"A 1");assert_eq!(app.history_controls().len(),2);assert_eq!(app.raw,raw);}).unwrap();
    // Compare actual shared jars/trust without replacing each App's own origin.
    let jar=session.cookies.clone();let trust=session.trust.clone();session.with_tab(one,|app|{assert!(Arc::ptr_eq(&app.cookies,&jar));assert!(Arc::ptr_eq(&app.trust,&trust));assert_eq!(app.location,a_location);}).unwrap();
    session.with_tab(two,|app|{assert!(Arc::ptr_eq(&app.cookies,&jar));assert!(Arc::ptr_eq(&app.trust,&trust));assert_eq!(app.location,b_location);}).unwrap();
}

#[test]
fn session_core_switch_cancels_old_input_capture_without_resetting_page_state(){
    let temp=Temp::new();let page=temp.page("capture.html","Capture");let mut initial=App::new();initial.open(&page);
    let mut session=adopt(initial,Limits::default());let(window,one)=first(&session);
    let (x,y)=session.with_tab(one,|app|{let p=point(app,"change");app.pointer_down(p.0,p.1,false);p}).unwrap();
    let two=session.new_tab(window).unwrap();session.switch_tab(window,one).unwrap();session.with_active(window,|app|{app.pointer_up(x,y);assert_eq!(app.document.title,"Capture");assert!(matches!(app.drag,Drag::None));}).unwrap();
    assert_eq!(session.active(window).unwrap(),Some(one));assert_ne!(one,two);
}

#[test]
fn session_core_close_active_refreshes_real_neighbor_viewport_and_shared_observations(){
    let temp=Temp::new();let page=temp.page("neighbor.html","Neighbor");let other=temp.page("other.html","Other");
    let mut initial=App::new();initial.open(&page);edit(&mut initial,"kept");let nodes=nodes_identity(&mut initial);let epoch=initial.script_epoch;
    let mut session=adopt(initial,Limits::default());let(window,one)=first(&session);let two=session.new_tab(window).unwrap();session.resize_window(window,1400,900).unwrap();
    let mut profile=session.profile.view().unwrap();let mut data=profile.data().clone();data.settings.dark_mode=!data.settings.dark_mode;let changed_mode=data.settings.dark_mode;profile.save(data).unwrap();
    session.history.configure(crate::history::Policy{enabled:true,retention_days:None,clear_on_exit:false},crate::history::now()).unwrap();
    session.with_tab(two,|app|{app.open(&other);app.test_wait_for_native_page();}).unwrap();
    let mut downloads=session.downloads.as_ref().unwrap().view().unwrap();downloads.start_received(received(),&temp.0.join("downloads"),session.trust.clone()).unwrap();
    let deadline=Instant::now()+Duration::from_secs(5);while session.downloads.as_ref().unwrap().active_count().unwrap()!=0{session.downloads.as_ref().unwrap().poll().unwrap();assert!(Instant::now()<deadline);thread::sleep(Duration::from_millis(2));}
    session.with_tab(one,|app|{assert_ne!(app.width,1400);assert_ne!(app.profile.data().settings.dark_mode,changed_mode);assert!(app.downloads.entries().is_empty());assert!(!app.browsing_history.data().policy.enabled);}).unwrap();
    session.close_tab(two).unwrap();assert_eq!(session.active(window).unwrap(),Some(one));
    session.with_active(window,|app|{assert_eq!((app.width,app.height),(1400,900));assert_eq!(app.profile.data().settings.dark_mode,changed_mode);assert_eq!(app.downloads.entries().len(),1);assert!(app.browsing_history.data().policy.enabled);assert_eq!(app.browsing_history.data().entries.len(),1);assert_eq!(nodes_identity(app),nodes);assert_eq!(app.script_epoch,epoch);assert_eq!(control_value(app),"kept");assert_eq!(app.document.title,"Neighbor");}).unwrap();
}

#[test]
fn session_core_checked_nonreused_ids_caps_foreign_sessions_and_stale_wakes(){
    let mut session=adopt(App::new(),Limits{tabs:2,windows:2,wakes:8,poll_tabs:1});let(window,one)=first(&session);let old_tab_wake=session.tab_wake(one).unwrap();
    let two=session.new_tab(window).unwrap();assert!(session.new_tab(window).is_err());let before=session.next_tab;
    session.close_tab(one).unwrap();let three=session.new_tab(window).unwrap();assert!(three.value()>two.value());assert!(session.with_tab(one,|_|()).is_err());assert!(session.new_window(500,400).is_err());assert_eq!(session.next_tab,before+1);
    session.close_tab(two).unwrap();let(other,tab)=session.new_window(500,400).unwrap();assert!(session.switch_tab(window,tab).is_err());
    let old_window_wake=session.window_wake(window).unwrap();session.close_window(window).unwrap();assert!(session.with_tab(three,|_|()).is_err());assert_eq!(session.active(other).unwrap(),Some(tab));
    while session.poll(1).unwrap().more{}old_tab_wake();old_window_wake();let report=session.poll(1).unwrap();assert_eq!(report.stale_wakes,2);
    session.next_tab=u64::MAX;assert!(session.new_tab(other).is_err());assert_eq!(session.tab_count(),1);session.next_window=u64::MAX;assert!(session.new_window(1,1).is_err());
    let mut foreign=adopt(App::new(),Limits::default());let(foreign_window,foreign_tab)=first(&foreign);
    assert_eq!(tab.value(),4);assert_eq!(foreign_tab.value(),1);assert_ne!(window,foreign_window);
    assert!(foreign.with_tab(one,|_|panic!("Foreign tab callback ran.")).is_err());assert!(foreign.close_tab(one).is_err());assert!(foreign.switch_tab(foreign_window,one).is_err());assert!(foreign.resize_window(window,1,1).is_err());assert!(foreign.close_window(window).is_err());assert_eq!(foreign.active(foreign_window).unwrap(),Some(foreign_tab));
}

#[test]
fn session_core_bounded_overflow_poll_serves_real_inactive_timers_without_hot_loop(){
    let temp=Temp::new();let mut session=adopt(App::new(),Limits{tabs:3,windows:1,wakes:1,poll_tabs:1});let(window,one)=first(&session);let two=session.new_tab(window).unwrap();let three=session.new_tab(window).unwrap();
    let tabs=[(one,"One"),(two,"Two"),(three,"Three")];
    let (notify,wakes)=mpsc::channel();
    for (id,name) in tabs {
        let path=temp.0.join(format!("{name}.html"));fs::write(&path,format!("<title>{name} waiting</title><p>{name}</p><script>setTimeout(function(){{document.title='{name} done';}},0);</script>")).unwrap();
        let routed=session.tab_wake(id).unwrap();
        let notify=notify.clone();
        session.with_tab(id,|app|{
            app.set_load_wake(Arc::new(move||{routed();let _=notify.send(());}));
            app.open(&path);
        }).unwrap();
    }
    let deadline=Instant::now()+Duration::from_secs(15);
    let (mut visits,mut taken)=(0,0);
    loop{
        let report=session.poll(1).unwrap();
        assert!(report.changed.len()<=1);
        // Several results of a page can wait, and a look takes one of them.
        taken+=report.changed.len();
        assert!(taken<=100,"The pages have no end of results.");
        if wakes.try_iter().count()!=0||!report.changed.is_empty(){visits=0;}
        assert!(Instant::now()<deadline,"The three owners did not finish their timer turns.");
        if report.more{
            visits+=1;
            assert!(visits<=6,"Mailbox continuation did not converge.");
            continue;
        }
        if tabs.iter().all(|(id,name)|session.observe_tab(*id,|a|a.document.title==format!("{name} done")).unwrap()){break;}
        let next=session.next_deadline().unwrap_or(deadline).min(deadline);
        let _=wakes.recv_timeout(next.saturating_duration_since(Instant::now()));
        visits=0;
    }
    for (id,name) in [(one,"One"),(two,"Two"),(three,"Three")] {session.with_tab(id,|app|assert_eq!(app.document.title,format!("{name} done"))).unwrap();}
}

#[test]
fn session_broadcast_runs_in_background_tabs_without_crossing_origin_or_session() {
    let site = Site::new("broadcast");
    let other_origin = Site::new("broadcast");
    let mut session = adopt(App::new(), Limits::default());
    let (window, sender) = first(&session);
    let first_receiver = session.new_tab(window).unwrap();
    let second_receiver = session.new_tab(window).unwrap();
    let foreign = session.new_tab(window).unwrap();
    let mut other_session = adopt(App::new(), Limits::default());
    let (_, isolated) = first(&other_session);
    for (id, peer) in [(first_receiver, &site), (second_receiver, &site), (foreign, &other_origin)] {
        session.with_tab(id, |app| app.open_address(&peer.url("/receive"))).unwrap();
    }
    other_session.with_tab(isolated, |app| app.open_address(&site.url("/receive"))).unwrap();
    let listening = |session: &Session, tab| {
        session.observe_tab(tab, |app| app.native_page_active() && !app.is_loading() &&
            app.document.title == "listen").unwrap()
    };
    until(&mut other_session, |session| listening(session, isolated));
    until(&mut session, |session| {
        [first_receiver, second_receiver, foreign].into_iter().all(|tab| listening(session, tab))
    });
    session.switch_tab(window, sender).unwrap();
    session.with_tab(sender, |app| app.open_address(&site.url("/send"))).unwrap();
    let title = |session: &Session, tab| session.observe_tab(tab, |app| app.document.title.clone()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(12);
    while title(&session, first_receiver) != "one+two" || title(&session, second_receiver) != "one+two" {
        session.poll(4).unwrap();
        assert!(Instant::now() < deadline, "sender:\n{}\nfirst receiver:\n{}\nsecond receiver:\n{}",
            session.observe_tab(sender, App::activity_report).unwrap(),
            session.observe_tab(first_receiver, App::activity_report).unwrap(),
            session.observe_tab(second_receiver, App::activity_report).unwrap());
        thread::sleep(Duration::from_millis(2));
    }
    for _ in 0..8 {
        session.poll(4).unwrap();
        other_session.poll(4).unwrap();
    }
    assert_eq!(title(&session, foreign), "listen");
    assert_eq!(title(&other_session, isolated), "listen");

    session.close_tab(first_receiver).unwrap();
    session.with_tab(second_receiver, |app| app.open_address(&site.url("/quiet"))).unwrap();
    until(&mut session, |session| title(session, second_receiver) == "quiet");
    session.with_tab(sender, |app| app.open_address(&site.url("/send"))).unwrap();
    until(&mut session, |session| session.observe_tab(sender, |app| !app.is_loading()).unwrap());
    for _ in 0..8 { session.poll(4).unwrap(); }
    assert_eq!(title(&session, second_receiver), "quiet");
}

#[test]
fn session_broadcast_keeps_every_kind_of_value() {
    let site = Site::new("broadcast");
    let mut session = adopt(App::new(), Limits::default());
    let (window, sender) = first(&session);
    let receiver = session.new_tab(window).unwrap();
    let title = |session: &Session, tab| session.observe_tab(tab, |app| app.document.title.clone()).unwrap();
    session.with_tab(receiver, |app| app.open_address(&site.url("/values-receive"))).unwrap();
    until(&mut session, |session| title(session, receiver) == "listen");
    session.with_tab(sender, |app| app.open_address(&site.url("/values-send"))).unwrap();
    until(&mut session, |session| !matches!(title(session, receiver).as_str(), "listen")
        || session.observe_tab(sender, |app| app.activity_report().contains("rror:")).unwrap());
    assert_eq!(title(&session, receiver), "all right", "{}\n{}",
        session.observe_tab(sender, App::activity_report).unwrap(), session.observe_tab(receiver, App::activity_report).unwrap());
}

#[test]
fn session_broadcast_never_joins_two_local_pages() {
    let temp = Temp::new();
    let path = temp.0.join("local.html");
    // Both tabs show the same file, and each has the origin "null".
    fs::write(&path, r#"<title>listen</title><body><script>
        var frame = document.createElement('iframe');
        frame.hidden = true;
        document.body.appendChild(frame);
        var own = new BroadcastChannel('local'), inner = new frame.contentWindow.BroadcastChannel('local'), heard = 0;
        own.onmessage = inner.onmessage = e => {
            if (e.origin !== 'null') throw Error('wrong origin ' + e.origin);
            document.title = 'heard ' + ++heard;
        };
        own.postMessage('to the frame');
        inner.postMessage('to the page');
    </script>"#).unwrap();
    let mut session = adopt(App::new(), Limits::default());
    let (window, listening) = first(&session);
    let sending = session.new_tab(window).unwrap();
    let title = |session: &Session, tab| session.observe_tab(tab, |app| {
        assert!(app.native_page_active() || app.is_loading());
        app.document.title.clone()
    }).unwrap();
    for tab in [listening, sending] {
        session.with_tab(tab, |app| app.open(&path)).unwrap();
        until(&mut session, |session| title(session, tab) == "heard 2");
    }
    for _ in 0..8 { session.poll(4).unwrap(); }
    // The page that was listening heard its own two messages and no more.
    assert_eq!(title(&session, listening), "heard 2");
    assert_eq!(title(&session, sending), "heard 2");
}

#[test]
fn session_broadcast_crosses_admitted_child_realms_and_discards_a_pending_detached_target() {
    let site = Site::new("broadcast-child");
    let mut session = adopt(App::new(), Limits::default());
    let (window, sender) = first(&session);
    let recipient = session.new_tab(window).unwrap();
    session.with_tab(recipient, |app| app.open_address(&site.url("/child-receive"))).unwrap();
    let title = |session: &Session, tab| session.observe_tab(tab, |app| app.document.title.clone()).unwrap();
    until(&mut session, |session| title(session, recipient) == "child ready");
    session.with_tab(sender, |app| app.open_address(&site.url("/child-send"))).unwrap();
    let deadline = Instant::now() + Duration::from_secs(12);
    while title(&session, recipient) != "child handled" || title(&session, sender) != "reply from child" {
        session.poll(4).unwrap();
        assert!(Instant::now() < deadline, "sender:\n{}\nrecipient:\n{}",
            session.observe_tab(sender, App::activity_report).unwrap(),
            session.observe_tab(recipient, App::activity_report).unwrap());
        thread::sleep(Duration::from_millis(2));
    }
}

#[derive(Debug,PartialEq)]
enum PeerRead { Accepted, PrefixConsumed, Failed, Held }

struct SplitHeader {
    prefix_len:usize,
    prefix_written:mpsc::Receiver<()>,
    notice:mpsc::Sender<PeerRead>,
}

struct Site {address:SocketAddr,stopped:Arc<AtomicBool>,requests:Arc<Mutex<Vec<String>>>,held:Arc<Mutex<Vec<String>>>,finished:Arc<Mutex<Vec<String>>>,read_errors:Arc<Mutex<Vec<String>>>,gate:Arc<(Mutex<bool>,Condvar)>,worker:Option<thread::JoinHandle<()>>}
impl Site {
    fn new(kind:&'static str)->Self{Self::with_split_header(kind,None)}
    fn with_split_header(kind:&'static str,mut probe:Option<SplitHeader>)->Self{
        let listener=TcpListener::bind("127.0.0.1:0").unwrap();let address=listener.local_addr().unwrap();listener.set_nonblocking(true).unwrap();
        let stopped=Arc::new(AtomicBool::new(false));let requests=Arc::new(Mutex::new(Vec::new()));let held=Arc::new(Mutex::new(Vec::new()));let finished=Arc::new(Mutex::new(Vec::new()));let gate=Arc::new((Mutex::new(false),Condvar::new()));
        let read_errors=Arc::new(Mutex::new(Vec::new()));let errors=read_errors.clone();
        let(stop,seen,holding,done,release)=(stopped.clone(),requests.clone(),held.clone(),finished.clone(),gate.clone());let worker=thread::spawn(move||{
            let mut peers=Vec::new();while !stop.load(Ordering::Relaxed){match listener.accept(){Ok((mut stream,_))=>{assert!(peers.len()<32,"Fixture connection bound exceeded.");let seen=seen.clone();let holding=holding.clone();let done=done.clone();let release=release.clone();let errors=errors.clone();let probe=probe.take();peers.push(thread::spawn(move||{
                // Only the listener polls. An accepted Winsock peer inherits its nonblocking mode.
                stream.set_nonblocking(false).unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(15))).unwrap();stream.set_write_timeout(Some(Duration::from_secs(15))).unwrap();
                if let Some(probe)=&probe {
                    if probe.notice.send(PeerRead::Accepted).is_err() || probe.prefix_written.recv_timeout(Duration::from_secs(15)).is_err(){return;}
                }
                let mut request=Vec::new();let mut byte=[0u8;1];
                while !request.ends_with(b"\r\n\r\n") {
                    let read=if request.len()==8192 {Err(std::io::ErrorKind::InvalidData)} else {stream.read_exact(&mut byte).map_err(|e|e.kind())};
                    if let Err(kind)=read {
                        let prefix=String::from_utf8_lossy(&request[..request.len().min(128)]);
                        let path=prefix.lines().next().and_then(|line|line.split_whitespace().nth(1));
                        errors.lock().unwrap().push(format!("header bytes={}, path={path:?}, error={kind:?}",request.len()));
                        if let Some(probe)=&probe {let _=probe.notice.send(PeerRead::Failed);}
                        return;
                    }
                    request.push(byte[0]);
                    if let Some(probe)=&probe {
                        if request.len()==probe.prefix_len {let _=probe.notice.send(PeerRead::PrefixConsumed);}
                    }
                }
                let text=String::from_utf8_lossy(&request);let path=text.lines().next().and_then(|line|line.split_whitespace().nth(1)).unwrap_or("/").to_owned();seen.lock().unwrap().push(path.clone());
                let (mime,body)=if path=="/" {
                    let content=match kind {"sheet"=>"<script>var sheet=document.createElement('link');sheet.rel='stylesheet';sheet.href='/held.css';sheet.onload=function(){document.title='LATE';};document.head.appendChild(sheet);</script>","script"=>"<script>var s=document.createElement('script');s.src='/held.js';document.body.appendChild(s);</script>","image"=>"<img src='/held.ppm' onload=\"document.title='LATE'\">","background"=>"<style>#box{background-image:url('/held.ppm')}</style>",_=>""};
                    ("text/html",format!("<!doctype html><html><head><title>Held owner</title><style>#box{{width:32px;height:32px;background:#008844}}</style></head><body><div id=box>Owner</div>{content}</body></html>").into_bytes())
                }else if matches!(path.as_str(), "/child-receive" | "/child-send") && kind=="broadcast-child" {
                    let content = if path == "/child-send" {
                        r#"<!doctype html><title>sending to child</title><body><script>
                          var root = new BroadcastChannel('between tabs');
                          root.onmessage = function(e) {
                            if (!e.isTrusted || e.target !== root || e.origin !== location.origin ||
                                e.source !== null || e.data.value !== 'reply' ||
                                Object.getPrototypeOf(e.data) !== Object.prototype)
                              throw Error('wrong reply from child');
                            document.title = 'reply from child';
                          };
                          var graph = {value: 'request'};
                          graph.self = graph;
                          root.postMessage(graph);
                        </script>"#
                    } else {
                        r#"<!doctype html><title>opening child</title><body><script>
                          function frame() {
                            var node = document.createElement('iframe');
                            node.hidden = true;
                            document.body.appendChild(node);
                            return node;
                          }
                          var name = 'between tabs', trace = '';
                          var keeper = new BroadcastChannel(name);
                          var old = frame(), oldRealm = old.contentWindow;
                          var stale = new oldRealm.BroadcastChannel(name);
                          stale.onmessage = function() {
                            trace += 'retired';
                            document.title = 'retired child handled';
                          };
                          keeper.onmessage = function(e) {
                            if (e.data.value !== 'request') return;
                            trace += 'parent';
                            document.body.removeChild(old);
                            e.data.value = 'changed by parent';
                            queueMicrotask(function() { trace += '+micro'; });
                          };
                          var child = frame().contentWindow;
                          var channel = new child.BroadcastChannel(name);
                          channel.onmessage = function(e) {
                            if (trace !== 'parent+micro' || e.currentTarget !== channel ||
                                e.target !== channel || !(e instanceof child.MessageEvent) ||
                                !e.isTrusted || e.source !== null || e.origin !== child.origin ||
                                Object.getPrototypeOf(e.data) !== child.Object.prototype ||
                                e.data.value !== 'request' || e.data.self !== e.data)
                              throw Error('wrong child delivery ' + trace);
                            channel.postMessage({value: 'reply'});
                            document.title = 'child handled';
                          };
                          document.title = 'child ready';
                        </script>"#
                    };
                    ("text/html",content.as_bytes().to_vec())
                }else if matches!(path.as_str(), "/receive" | "/send" | "/quiet" | "/values-receive" | "/values-send") && kind=="broadcast" {
                    let content = match path.as_str() {
                        "/send" => r#"<!doctype html><title>sending</title><body><script>
                          let send = new BroadcastChannel('domain\ud800');
                          let graph = {first: 'one'}; graph.self = graph;
                          send.postMessage(graph);
                          graph.first = 'mutated';
                          send.postMessage('two');
                          document.title = 'sent';
                        </script>"#,
                        "/values-send" => r#"<!doctype html><title>sending</title><body><script>
                          let send = new BroadcastChannel('values');
                          let bytes = new Uint8Array([1, 2, 3, 4, 5, 6, 7, 8]);
                          let error = new RangeError('too far'), point = new DOMPoint(1, 2, 3, 4);
                          let shared = {name: 'shared'};
                          for (let value of [undefined, null, true, -0, 12345678901234567890n, 'a\ud800', '\u{1F600}'])
                            send.postMessage(value);
                          send.postMessage({
                            date: new Date(86400000), map: new Map([[shared, 1], ['self', shared]]), set: new Set([shared, NaN]),
                            pattern: /a+(?<rest>b)\/\n/giu, bytes, part: new Int16Array(bytes.buffer, 2, 2),
                            view: new DataView(bytes.buffer, 1, 3), error, list: [1, , 3], boxed: [Object(false), Object(7), Object('x'), Object(5n)],
                            point, matrix: new DOMMatrix([1, 2, 3, 4, 5, 6]), quad: new DOMQuad(point, point, point, point),
                            file: new File(['abc'], 'a.txt', {type: 'text/plain', lastModified: 5}),
                            fault: new DOMException('no', 'AbortError'),
                          });
                          document.title = 'sent';
                        </script>"#,
                        "/values-receive" => r#"<!doctype html><title>opening receiver</title><body><script>
                          let live = new BroadcastChannel('values'), simple = [], wrong = [];
                          let check = (name, right) => { if (!right) wrong.push(name); };
                          live.onmessage = e => {
                            let data = e.data;
                            if (data === null || typeof data !== 'object') { simple.push(data); return; }
                            check('simple', simple.length === 7 && simple[0] === undefined && simple[1] === null && simple[2] === true
                              && Object.is(simple[3], -0) && simple[4] === 12345678901234567890n
                              && simple[5].charCodeAt(1) === 0xd800 && simple[6] === '\u{1F600}');
                            check('date', data.date.getTime() === 86400000);
                            let keys = Array.from(data.map.keys());
                            check('map', keys[0].name === 'shared' && data.map.get('self') === keys[0] && data.set.has(keys[0]) && data.set.has(NaN));
                            let match = data.pattern.exec('AAB/\n');
                            check('pattern', data.pattern.flags === 'giu' && data.pattern.source === 'a+(?<rest>b)\\/\\n' && match.groups.rest === 'B');
                            check('bytes', data.bytes.join() === '1,2,3,4,5,6,7,8' && data.part.join() === '1027,1541'
                              && data.part.buffer === data.bytes.buffer && data.view.byteLength === 3 && data.view.getUint8(0) === 2);
                            check('error', data.error instanceof RangeError && data.error.message === 'too far');
                            check('list', data.list.length === 3 && !(1 in data.list));
                            check('boxed', data.boxed[0].valueOf() === false && data.boxed[1].valueOf() === 7
                              && data.boxed[2].valueOf() === 'x' && data.boxed[3].valueOf() === 5n);
                            check('point', data.point.w === 4 && data.matrix.e === 5 && data.quad.p3.y === 2);
                            check('file', data.file.name === 'a.txt' && data.file.size === 3 && data.file.type === 'text/plain' && data.file.lastModified === 5);
                            check('fault', data.fault.name === 'AbortError' && data.fault.message === 'no');
                            document.title = wrong.length ? 'wrong ' + wrong.join() : 'all right';
                          };
                          document.title = 'listen';
                        </script>"#,
                        "/receive" => r#"<!doctype html><title>opening receiver</title><body><script>
                          let live = new BroadcastChannel('domain\ud800');
                          let closed = new BroadcastChannel('domain\ud800');
                          let other = new BroadcastChannel('domain\ufffd');
                          closed.onmessage = other.onmessage = () => document.title = 'wrong recipient';
                          closed.close();
                          let trace = '';
                          live.onmessage = e => {
                            if (e.target !== live || e.currentTarget !== live ||
                                !e.isTrusted || e.origin !== location.origin || e.source !== null ||
                                e.ports.length !== 0) throw Error('wrong broadcast event');
                            if (e.data.first === 'one' && e.data.self === e.data) {
                              trace += e.data.first;
                              queueMicrotask(() => trace += '+');
                            } else if (e.data === 'two') {
                              document.title = trace + e.data;
                            } else throw Error('wrong broadcast payload');
                          };
                          document.title = 'listen';
                        </script>"#,
                        _ => "<!doctype html><title>quiet</title><p>Replacement document</p>",
                    };
                    ("text/html",content.as_bytes().to_vec())
                }else if path=="/held.css"{("text/css",b"#box{width:900px;background:#ff0000}".to_vec())}
                else if path=="/held.js"{("text/javascript",b"document.title='LATE';location.href='/escaped';".to_vec())}
                else if path=="/held.bin"{("application/octet-stream",b"browser held download".to_vec())}
                else if path=="/held.ppm"{let mut data=b"P6\n2 2\n255\n".to_vec();data.extend([0,0,255].repeat(4));("image/x-portable-pixmap",data)}else{("text/plain",b"Not a fixture route".to_vec())};
                let header=format!("HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\nContent-Security-Policy: default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self'; object-src 'none'\r\n\r\n",body.len());let _=stream.write_all(header.as_bytes());
                if path.starts_with("/held."){
                    holding.lock().unwrap().push(path.clone());
                    if let Some(probe)=&probe {let _=probe.notice.send(PeerRead::Held);}
                    let(open,_)=release.1.wait_timeout_while(release.0.lock().unwrap(),Duration::from_secs(30),|open|!*open).unwrap();
                    // Timeout is fixture failure, never implicit publication.
                    if !*open{return;}drop(open);
                }
                let _=stream.write_all(&body);
                done.lock().unwrap().push(path);
            }));},Err(error) if error.kind()==std::io::ErrorKind::WouldBlock=>thread::sleep(Duration::from_millis(1)),Err(error)=>panic!("{error}")}}
            for peer in peers{peer.join().unwrap();}
        });Self{address,stopped,requests,held,finished,read_errors,gate,worker:Some(worker)}
    }
    fn url(&self,path:&str)->String{format!("http://{}{path}",self.address)}
    fn seen(&self,path:&str)->bool{self.requests.lock().unwrap().iter().any(|p|p==path)}
    fn held(&self,path:&str)->bool{self.held.lock().unwrap().iter().any(|p|p==path)}
    fn finished(&self,path:&str)->bool{self.finished.lock().unwrap().iter().any(|p|p==path)}
    fn observations(&self)->String {
        format!("requests={:?}, held={:?}, finished={:?}, read errors={:?}",
            self.requests.lock().unwrap(),self.held.lock().unwrap(),self.finished.lock().unwrap(),self.read_errors.lock().unwrap())
    }
    fn release(&self){*self.gate.0.lock().unwrap()=true;self.gate.1.notify_all();}
}
impl Drop for Site{fn drop(&mut self){self.release();self.stopped.store(true,Ordering::Relaxed);if let Some(worker)=self.worker.take(){worker.join().unwrap();}}}

#[test]
fn session_held_peer_reads_split_image_request_before_holding_and_releasing_body() {
    let path="/held.ppm";
    let prefix=b"GET /held.ppm HTTP/1.1\r\nHost: localhost\r\n";
    let (prefix_written,admit_read)=mpsc::channel();
    let (notice,events)=mpsc::channel();
    let site=Site::with_split_header("image",Some(SplitHeader {prefix_len:prefix.len(),prefix_written:admit_read,notice}));
    let mut client=std::net::TcpStream::connect(site.address).unwrap();
    let timeout=Duration::from_secs(5);
    client.set_read_timeout(Some(timeout)).unwrap();
    client.set_write_timeout(Some(timeout)).unwrap();
    assert_eq!(events.recv_timeout(timeout),Ok(PeerRead::Accepted),"{}",site.observations());
    client.write_all(prefix).unwrap();
    prefix_written.send(()).unwrap();
    assert_eq!(events.recv_timeout(timeout),Ok(PeerRead::PrefixConsumed),"{}",site.observations());
    // The peer has consumed exactly the first fragment. Withhold the final
    // blank line and observe its next real socket read before completing it.
    assert_eq!(events.recv_timeout(Duration::from_millis(200)),Err(mpsc::RecvTimeoutError::Timeout),"{}",site.observations());
    assert!(!site.seen(path)&&!site.held(path)&&!site.finished(path),"{}",site.observations());
    client.write_all(b"\r\n").unwrap();
    assert_eq!(events.recv_timeout(timeout),Ok(PeerRead::Held),"{}",site.observations());
    let expected=b"HTTP/1.1 200 OK\r\nContent-Type: image/x-portable-pixmap\r\nContent-Length: 23\r\nConnection: close\r\nContent-Security-Policy: default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self'; object-src 'none'\r\n\r\n";
    let mut header=vec![0;expected.len()];
    client.read_exact(&mut header).unwrap();
    assert_eq!(header.as_slice(),expected);
    assert!(site.seen(path)&&site.held(path)&&!site.finished(path),"{}",site.observations());
    site.release();
    let mut body=Vec::new();
    client.take(24).read_to_end(&mut body).unwrap();
    assert_eq!(body,b"P6\n2 2\n255\n\0\0\xff\0\0\xff\0\0\xff\0\0\xff");
    assert!(site.finished(path),"{}",site.observations());
}

#[test]
fn session_core_close_consumes_held_script_stylesheet_image_and_background_owners(){
    for(kind,resource)in[("sheet","/held.css"),("script","/held.js"),("image","/held.ppm"),("background","/held.ppm")]{
        let temp=Temp::new();let survivor=temp.page("survivor.html","Survivor");let site=Site::new(kind);let mut session=adopt(App::new(),Limits::default());let(window,closing)=first(&session);let alive=session.new_tab(window).unwrap();
        session.with_tab(alive,|app|{app.open(&survivor);edit(app,"survives");let x=app.width-20;let y=app.content_top()+app.viewport_height()-24;app.pointer_down(x,y,false);app.pointer_up(x,y);app.test_wait_for_native_page();assert!(matches!(app.focus,Focus::Page));}).unwrap();
        session.with_tab(closing,|app|app.open_address(&site.url("/"))).unwrap();
        if kind=="image" {
            // Deliberately let the parser resource arrive before the UI polls
            // its queued first paint. Request arrival is not document commit.
            let deadline=Instant::now()+Duration::from_secs(15);
            while !site.held(resource){assert!(Instant::now()<deadline,"{kind}: parser resource did not arrive. {}",site.observations());thread::sleep(Duration::from_millis(2));}
        }
        until(&mut session,|session|site.held(resource)&&session.with_tab(closing,|app|!app.failed&&app.document.title=="Held owner").unwrap());
        session.with_tab(closing,|app|assert_eq!(app.document.title,"Held owner")).unwrap();
        assert!(!site.finished(resource),"{kind}: held response completed before close.");
        let retired:Vec<Box<dyn Fn()->bool>>=session.with_tab(closing,|app|{
            let mut probes:Vec<Box<dyn Fn()->bool>>=Vec::new();
            if let Some(worker)=&app.worker{probes.push(Box::new(worker.retirement_probe()));}
            if let Some(worker)=&app.dynamic_scripts{probes.push(Box::new(worker.retirement_probe()));}
            if let Some(worker)=&app.dynamic_stylesheets{probes.push(Box::new(worker.retirement_probe()));}
            if let Some(worker)=&app.dynamic_images{probes.push(Box::new(worker.retirement_probe()));}
            assert!(!probes.is_empty()&&probes.iter().all(|probe|!probe()));probes
        }).unwrap();
        let before=session.with_tab(alive,|app|(app.raw.clone(),app.script_epoch,nodes_identity(app),app.draw().pixels.clone(),control_value(app))).unwrap();let stale=session.tab_wake(closing).unwrap();
        session.close_tab(closing).unwrap();assert!(session.with_tab(closing,|_|()).is_err());let replacement=session.new_tab(window).unwrap();assert_ne!(replacement,closing);site.release();stale();
        until(&mut session,|_|site.finished(resource)&&retired.iter().all(|probe|probe()));
        let deadline=Instant::now()+Duration::from_secs(15);
        while session.poll(4).unwrap().more{assert!(Instant::now()<deadline,"{kind}: retired wakes did not drain.");}
        assert!(!site.seen("/escaped"),"A retired script performed navigation.");session.with_tab(replacement,|app|{assert_ne!(app.document.title,"LATE");assert!(app.styles.is_empty());assert!(app.backgrounds.is_empty());}).unwrap();
        session.with_tab(alive,|app|{assert_eq!(app.raw,before.0);assert_eq!(app.script_epoch,before.1);assert_eq!(nodes_identity(app),before.2);assert_eq!(app.draw().pixels,before.3);assert_eq!(control_value(app),before.4);assert_eq!(app.document.title,"Survivor");}).unwrap();
    }
}

#[test]
fn session_core_adopts_live_download_authority_without_cancelling_on_tab_close(){
    let temp=Temp::new();let site=Site::new("download");let mut app=App::new();let mut data=app.profile.data().clone();data.settings.download_folder=Some(temp.0.join("downloads").display().to_string());app.profile.save(data).unwrap();
    let location=navigation::address(&site.url("/held.bin"),&Location::home()).unwrap();app.download_location(location,None);
    let deadline=Instant::now()+Duration::from_secs(5);while !site.seen("/held.bin"){assert!(Instant::now()<deadline);thread::sleep(Duration::from_millis(2));}
    let mut session=adopt(app,Limits::default());let(window,tab)=first(&session);session.close_tab(tab).unwrap();assert_eq!(session.downloads.as_ref().unwrap().active_count().unwrap(),1);site.release();until(&mut session,|session|session.downloads.as_ref().unwrap().active_count().unwrap()==0);
    let replacement=session.new_tab(window).unwrap();session.with_tab(replacement,|app|{assert_eq!(app.downloads.entries().len(),1);let entry=&app.downloads.entries()[0];assert_eq!(entry.status,crate::downloads::Status::Complete);assert_eq!(fs::read(entry.path.as_ref().unwrap()).unwrap(),b"browser held download");}).unwrap();
}

#[test]
fn session_core_consumed_media_owner_retires_source_tokens_without_notifications(){
    let mut app=App::new();app.open(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tools/fixtures/authored-video.html"));app.wait_for_load();let snapshot=app.embedded_video_snapshot().unwrap();let tasks=crate::media_tasks::WindowTasks::of(snapshot.tasks);let film=tasks.source(snapshot.film);
    assert!(!film.retired());let mut session=adopt(app,Limits::default());let(_,tab)=first(&session);session.close_tab(tab).unwrap();assert!(film.retired());assert!(!tasks.has_pending());assert_eq!(session.tab_count(),0);
}

#[test]
fn session_core_shared_history_clears_only_explicit_final_shutdown_and_retries_failure(){
    let temp=Temp::new();let page=temp.page("history.html","History");let file=temp.0.join("history.txt");let mut store=crate::history::Store::open(file.clone()).unwrap();store.configure(crate::history::Policy{enabled:true,retention_days:None,clear_on_exit:true},crate::history::now()).unwrap();
    let mut app=App::new();app.attach_browsing_history(store);app.open(&page);let mut session=adopt(app,Limits::default());let(window,one)=first(&session);let two=session.new_tab(window).unwrap();session.with_tab(two,|app|{app.open(&page);app.test_wait_for_native_page();}).unwrap();let before=fs::read(&file).unwrap();
    session.close_tab(one).unwrap();session.close_tab(two).unwrap();assert_eq!(fs::read(&file).unwrap(),before);assert_eq!(crate::history::Store::open(file.clone()).unwrap().data().entries.len(),2);
    let original=fs::metadata(&file).unwrap().permissions();let mut readonly=original.clone();readonly.set_readonly(true);fs::set_permissions(&file,readonly).unwrap();assert!(session.shutdown(crate::history::now()).is_err());assert_eq!(session.tab_count(),0);assert!(session.new_window(1,1).is_err());assert_eq!(fs::read(&file).unwrap(),before);
    fs::set_permissions(&file,original).unwrap();let done=session.shutdown(crate::history::now()).unwrap();assert_eq!(done.history_removed,2);assert!(crate::history::Store::open(file.clone()).unwrap().data().entries.is_empty());let after=fs::read(&file).unwrap();assert_eq!(session.shutdown(crate::history::now()).unwrap().history_removed,0);assert_eq!(fs::read(&file).unwrap(),after);
}

#[test]
fn clear_site_data_execution_contexts_retires_same_origin_tabs() {
    let temp = Temp::new();
    let page = temp.page("signed-in.html", "Signed in");
    let other = temp.page("other.html", "Other site");
    let secure = crate::url::parse("https://account.example.test/logout").unwrap().0;
    let unrelated = crate::url::parse("https://other.example.org/").unwrap().0;
    let mut first_app = App::new();
    first_app.open(&page);
    first_app.test_wait_for_native_page();
    first_app.location = crate::navigation::Location { url: Some(secure.clone()), path: None, root: None, fragment: None };
    let mut session = adopt(first_app, Limits::default());
    let (window, first) = first(&session);
    let second = session.new_tab(window).unwrap();
    session.with_tab(second, |app| {
        app.open(&page);
        app.test_wait_for_native_page();
        app.location = crate::navigation::Location { url: Some(secure.clone()), path: None, root: None, fragment: None };
    }).unwrap();
    let foreign = session.new_tab(window).unwrap();
    session.with_tab(foreign, |app| {
        app.open(&other);
        app.test_wait_for_native_page();
        app.location = crate::navigation::Location { url: Some(unrelated), path: None, root: None, fragment: None };
    }).unwrap();
    let before = session.observe_tab(second, |app| app.script_epoch).unwrap();
    let first_request = session.observe_tab(first, |app| app.next_request).unwrap();
    let second_request = session.observe_tab(second, |app| app.next_request).unwrap();
    let foreign_request = session.observe_tab(foreign, |app| app.next_request).unwrap();
    let headers = vec![("Clear-Site-Data".into(), "\"executionContexts\"".into())];
    let secure_origin = secure.origin();
    let access = crate::cookies::Access::new(Some(&secure_origin), &secure);
    let generation = session.cookies.clear_generation().unwrap();
    crate::http::store_response_cookies(Some(&session.cookies), &secure, access, true, Some(generation), &headers).unwrap();
    assert!(session.observe_tab(first, |app| app.context_clear_pending()).unwrap());
    assert!(session.observe_tab(second, |app| app.context_clear_pending()).unwrap());
    assert!(session.observe_tab(foreign, |app| app.context_clear_pending()).unwrap());
    session.with_tab(second, |app| {
        app.current_request = crate::http::Request::FormPost {
            body: b"private=old".to_vec(),
            origin: Some(secure.clone()),
            encoding: crate::http::FormPostEncoding::UrlEncoded,
        };
        assert!(app.poll_context_clear());
        assert!(app.pending.as_ref().is_some_and(|pending|
            matches!(pending.request, crate::http::Request::Get)));
        assert!(app.resubmission.is_none());
    }).unwrap();
    for _ in 0..3 { session.poll(16).unwrap(); }
    for tab in [first, second] {
        session.observe_tab(tab, |app| {
            assert_eq!(app.context_clear_seen, 1);
            assert!(!app.document.scripting_enabled);
            assert!(app.scripting.is_none());
            assert!(app.next_request > if tab == first { first_request } else { second_request });
        }).unwrap();
    }
    assert_eq!(session.observe_tab(second, |app| app.script_epoch).unwrap(), before);
    session.observe_tab(foreign, |app| {
        assert_eq!(app.document.title, "Other site");
        assert_eq!(app.context_clear_seen, 0);
        assert_eq!(app.next_request, foreign_request);
    }).unwrap();
}

#[test]
fn waiting_events_ring_the_bell_once_until_they_are_taken() {
    use std::sync::atomic::AtomicBool;
    let mailbox=Mailbox::new(2).unwrap();
    let (window,tab)=(WindowId{generation:1,serial:1},|serial|TabId{generation:1,serial});
    let rings=Arc::new(AtomicU64::new(0));let heard=Arc::new(AtomicBool::new(true));
    // Events from before the bell wait for the next turn of the window.
    mailbox.send(Event::Tab(window,tab(1)));assert!(mailbox.pending());
    let (count,answer)=(rings.clone(),heard.clone());
    mailbox.set_bell(Arc::new(move||{count.fetch_add(1,Ordering::Relaxed);answer.load(Ordering::Relaxed)}));
    let rung=||rings.swap(0,Ordering::Relaxed);
    // An event that waits already rings too, because nobody has heard of it.
    mailbox.send(Event::Tab(window,tab(1)));assert_eq!(rung(),1);
    mailbox.send(Event::Tab(window,tab(2)));mailbox.send(Event::Tab(window,tab(3)));mailbox.wake(Event::Downloads)();assert_eq!(rung(),0);
    let (events,overflow)=mailbox.drain().unwrap();assert_eq!((events.len(),overflow),(2,true));
    mailbox.send(Event::Downloads);assert_eq!(rung(),1);
    // A bell that nobody hears rings again with the next event.
    mailbox.drain().unwrap();heard.store(false,Ordering::Relaxed);
    mailbox.send(Event::Tab(window,tab(1)));mailbox.send(Event::Tab(window,tab(1)));assert_eq!(rung(),2);
    heard.store(true,Ordering::Relaxed);
    mailbox.send(Event::Tab(window,tab(2)));mailbox.send(Event::Downloads);assert_eq!(rung(),1);
    // A mark is silent, and the event after it is not.
    mailbox.drain().unwrap();mailbox.mark(Event::Tab(window,tab(1)));assert_eq!((rung(),mailbox.pending()),(0,true));
    mailbox.send(Event::Tab(window,tab(1)));assert_eq!((rung(),mailbox.drain().unwrap().0.len()),(1,1));
    mailbox.close();mailbox.mark(Event::Downloads);mailbox.send(Event::Tab(window,tab(4)));assert_eq!((rung(),mailbox.pending()),(0,false));
}
