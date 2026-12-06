use super::*;
use std::sync::{Condvar, Mutex};

const TITLE: &str = "Native layout input interval";
struct Gate { started:bool, release:bool, cancelled:Option<bool>, worker:Option<std::thread::ThreadId> }
static GATE: (Mutex<Option<Gate>>,Condvar)=(Mutex::new(None),Condvar::new());

fn observe_format(title:&str,interrupt:&crate::javascript::ExecutionInterrupt){
    if title!=TITLE{return;}
    let mut slot=GATE.0.lock().unwrap();
    let Some(gate)=slot.as_mut() else{return};
    if gate.started {return;}
    gate.started=true;
    gate.worker=Some(std::thread::current().id());
    let (mut slot,_)=GATE.1.wait_timeout_while(slot,Duration::from_secs(8),|slot|slot.as_ref().is_some_and(|g|!g.release)).unwrap();
    if let Some(gate)=slot.as_mut(){gate.cancelled=Some(interrupt.is_cancelled());}
}
struct Observe;
impl Drop for Observe{
    fn drop(&mut self){
        *crate::layout::WORKER_FORMAT_OBSERVER.lock().unwrap()=None;
        *GATE.0.lock().unwrap()=None;
        GATE.1.notify_all();
    }
}

#[test]
fn hidden_native_window_accepts_pointer_f6_and_stop_during_worker_layout(){
    ui_thread(||unsafe{
        let files=LinkFiles::new("");
        let path=files.0.join("layout.html");
        fs::write(&path,format!("<!doctype html><title>{TITLE}</title><style>p{{display:block;margin:2px}}</style>{}",
            "<p>Layout row</p>".repeat(96))).unwrap();
        let shell=Shell::new(files.app());
        *GATE.0.lock().unwrap()=Some(Gate{started:false,release:false,cancelled:None,worker:None});
        *crate::layout::WORKER_FORMAT_OBSERVER.lock().unwrap()=Some(observe_format);
        let _registration=Observe;
        let origin=shell.origin();
        with_tab(origin,|app|{app.set_javascript_enabled(true);app.open(&path);}).unwrap();
        pump_until(&shell,"worker entering viewport formatting",||GATE.0.lock().unwrap().as_ref().unwrap().started);
        assert_ne!(GATE.0.lock().unwrap().as_ref().unwrap().worker,Some(std::thread::current().id()));
        let (x,y)=observe_tab(origin,|a|a.native_test_address_point()).unwrap();
        let client=packed(x,y+crate::app::session::window_ui::STRIP_HEIGHT);
        assert_ne!(PostMessageW(shell.hwnd,0x0201,1,client),0);
        assert_ne!(PostMessageW(shell.hwnd,0x0202,0,client),0);
        pump_until(&shell,"pointer focusing the address bar during formatting",||
            observe_tab(origin,|a|a.native_test_address_focused()).unwrap());
        fn observe_f6(hwnd:Handle){
            if let Some(origin)=(unsafe{binding(hwnd)}).and_then(owner_for){
                if observe_tab(origin,|app|app.native_test_address_focused()).unwrap_or(false){
                    FOCUSED.with(|v|v.set(true));
                }
            }
        }
        std::thread_local!{static FOCUSED:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
        TEST_F6_DISPATCHED.with(|slot|slot.set(Some(observe_f6)));
        post_key(shell.hwnd,F6,0x00400001);
        pump_until(&shell,"F6 dispatch during formatting",||FOCUSED.with(|v|v.get()));
        TEST_F6_DISPATCHED.with(|slot|slot.set(None));
        post_key(shell.hwnd,0x1b,0x00010001);
        pump_until(&shell,"Stop on the native thread",||observe_tab(origin,|a|a.status=="Loading stopped.").unwrap());
        GATE.0.lock().unwrap().as_mut().unwrap().release=true;
        GATE.1.notify_all();
        pump_until(&shell,"layout observing its own cancellation",||GATE.0.lock().unwrap().as_ref().unwrap().cancelled.is_some());
        assert_eq!(GATE.0.lock().unwrap().as_ref().unwrap().cancelled,Some(true));
        with_tab(origin,|a|a.open(&files.0.join("target.html"))).unwrap();
        pump_until(&shell,"fresh navigation after layout cancellation",||observe_tab(origin,|a|
            a.native_page_frame().is_some_and(|frame|frame.title=="Native destination")).unwrap());
    });
}
