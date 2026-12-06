//! Native frame ownership across a reentrant change on a test-owned HWND.
use super::*;

#[test]
fn hidden_main_paint_discards_superseded_frame_and_accepts_the_current_tab() {
    unsafe fn replace_tab(route: Binding) {
        let window = route.owner.window();
        edit(|browser| browser.ui.new_tab(&mut browser.session, window)).unwrap();
    }

    ui_thread(|| unsafe {
        let shell = Shell::new(App::new());
        let route = binding(shell.hwnd).unwrap();
        let original = shell.origin();
        InvalidateRect(shell.hwnd, null(), 0);
        TEST_PAINT_REENTRY.with(|slot| slot.set(Some(replace_tab)));
        assert!(!paint_main(route, shell.initial), "presented pixels prepared for the old tab");
        assert_ne!(shell.origin().tab, original.tab);
        assert!(paint_main(route, shell.initial), "the replacement frame was not admitted");
    });
}
