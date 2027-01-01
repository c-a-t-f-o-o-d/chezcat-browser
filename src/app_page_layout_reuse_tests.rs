//! A page shows its last layout again while nothing has changed that it
//! depends on, and never one that is out of date.
use super::*;
use crate::layout::ViewportLayout;

struct Shown {
    app: App,
    request: ViewportRequest,
    page: PageDocument,
    signal: ExecutionInterrupt,
}

impl Shown {
    fn new(markup: &str) -> Self {
        let mut app = App::new();
        app.resize(450, 340);
        app.scripts_enabled = true;
        let mut page = PageDocument::new(html::parse(markup));
        page.document.scripting_enabled = true;
        let mut realm = page.start_scripting().unwrap();
        realm.set_geometry(crate::script_geometry::Geometry::new(app.width - 12, app.viewport_height(), 1.0, &HashMap::new(), HashMap::new(), &app.fonts));
        // As in a tab: the events of the start come in turns of their own.
        page.turn().start_native_page(realm, &[], &crate::csp::PolicySet::default());
        let request = app.capture_viewport_request(1, None).unwrap();
        Self { app, request, page, signal: ExecutionInterrupt::new() }
    }

    fn draw(&mut self) -> (NativePageFrame, Arc<ViewportLayout>) {
        let frame = self.request.render(&mut self.page, &self.signal).unwrap();
        (frame, self.page.layout.clone().unwrap())
    }

    /// The same frame with a layout of its own.
    fn draw_anew(&mut self) -> (NativePageFrame, Arc<ViewportLayout>) {
        self.page.laid_out = None;
        self.draw()
    }

    fn run(&mut self, source: &str) {
        let PageDocument { document, forms, scripting, .. } = &mut self.page;
        let realm = scripting.as_mut().unwrap();
        assert_eq!(realm.console_eval(document, forms, source).errors, 0, "{source}: {}", realm.report());
    }

    fn node(&self, id: &str) -> usize {
        (0..self.page.document.nodes.len()).find(|&node| self.page.document.attr(node, "id") == Some(id)).unwrap()
    }
}

const PAGE: &str = "<!doctype html><style>body{margin:0}#box{width:80px;height:20px;background:#aa3311}.wide{width:160px!important}\
    #field:focus{width:90px}#box:hover{height:30px}input:checked{margin-left:40px}#field:invalid{height:40px}#panel{width:60px;height:30px;overflow:auto}\
    </style><div id=box>text</div><input id=field value=one><input id=check type=checkbox><select id=list><option>a<option>b</select>\
    <div id=panel><div style='height:300px;background:#2244aa'>in</div></div><div style='height:2000px'>far</div>";

fn same(one: &NativePageFrame, other: &NativePageFrame, what: &str) {
    assert!(one.canvas.pixels == other.canvas.pixels, "{what}: pixels");
    assert!(one.shown.texts == other.shown.texts && one.shown.parts == other.shown.parts, "{what}: texts");
    assert!(one.shown.controls == other.shown.controls && one.shown.aims.regions == other.shown.aims.regions, "{what}: targets");
    assert_eq!((one.scroll_x, one.scroll), (other.scroll_x, other.scroll), "{what}");
}

#[test]
fn the_layout_stays_until_something_changes_it() {
    for (source, stays) in [
        ("1", true), ("setTimeout(function(){},1000)", true), ("box.offsetWidth", true),
        // This adds an element, if only to the head.
        ("document.title='other'", false),
        ("field.value='two'", false),
        ("box.className='wide'", false), ("box.style.height='50px'", false), ("box.style.background='#117733'", false),
        ("box.textContent='longer text'", false), ("document.body.appendChild(document.createElement('hr'))", false),
        ("box.style.width='10px';box.offsetWidth", false), ("check.checked=true", false), ("field.setCustomValidity('no')", false),
        ("field.focus()", false), ("scrollTo(0,150)", false), ("panel.scrollTop=40", false),
    ] {
        let (mut kept, mut reference) = (Shown::new(PAGE), Shown::new(PAGE));
        let names = "var box=document.getElementById('box'),field=document.getElementById('field'),check=document.getElementById('check'),panel=document.getElementById('panel');";
        kept.run(names);
        reference.run(names);
        let (_, first) = kept.draw();
        let (again, second) = kept.draw();
        assert!(Arc::ptr_eq(&first, &second), "{source}");
        reference.draw_anew();
        same(&again, &reference.draw_anew().0, source);
        kept.run(source);
        reference.run(source);
        let (after, third) = kept.draw();
        same(&after, &reference.draw_anew().0, source);
        assert_eq!(Arc::ptr_eq(&second, &third), stays, "{source}");
        let (last, fourth) = kept.draw();
        same(&last, &reference.draw_anew().0, source);
        assert!(Arc::ptr_eq(&third, &fourth), "{source}");
    }
}

#[test]
fn the_pointer_and_another_view_get_their_own_layout() {
    let mut shown = Shown::new(PAGE);
    let (_, first) = shown.draw();
    let node = shown.node("box");
    shown.page.document.native_hover.set(Some(node));
    let (_, hovered) = shown.draw();
    assert!(!Arc::ptr_eq(&first, &hovered));
    assert_eq!(hovered.border_rects[node].unwrap().height, 30);
    // The window asks again, with the same size.
    shown.request = shown.app.capture_viewport_request(2, None).unwrap();
    let (_, asked) = shown.draw();
    assert!(!Arc::ptr_eq(&hovered, &asked));
    shown.app.resize(300, 340);
    shown.request = shown.app.capture_viewport_request(3, None).unwrap();
    let (narrow, _) = shown.draw();
    assert_eq!(narrow.canvas.width, 300);
}

#[test]
fn a_user_who_changes_a_control_sees_it() {
    let (mut kept, mut reference) = (Shown::new(PAGE), Shown::new(PAGE));
    let (_, mut before) = kept.draw();
    reference.draw();
    let (check, field) = (kept.node("check"), kept.node("field"));
    // The styles of this page ask for both states.
    let changes: [(&str, &dyn Fn(&mut Forms)); 2] = [
        ("checked", &|forms| forms.controls.get_mut(&check).unwrap().checked = true),
        ("text", &|forms| forms.controls.get_mut(&field).unwrap().value.set("typed")),
    ];
    for (what, change) in changes {
        change(&mut kept.page.forms);
        change(&mut reference.page.forms);
        let (frame, layout) = kept.draw();
        same(&frame, &reference.draw_anew().0, what);
        assert!(!Arc::ptr_eq(&before, &layout), "{what}");
        before = layout;
    }
    // A layout whose styles ask for no state stays. The painter reads the text.
    let plain = "<!doctype html><input id=field value=one>";
    let (mut kept, mut reference) = (Shown::new(plain), Shown::new(plain));
    let (first, before) = kept.draw();
    let field = kept.node("field");
    for shown in [&mut kept, &mut reference] { shown.page.forms.controls.get_mut(&field).unwrap().value.set("typed"); }
    let (frame, layout) = kept.draw();
    assert!(Arc::ptr_eq(&before, &layout) && first.canvas.pixels != frame.canvas.pixels);
    same(&frame, &reference.draw_anew().0, "plain");
}

#[test]
fn views_with_work_of_their_own_make_a_layout() {
    // The report of the scripts can change without the document.
    let mut shown = Shown::new(PAGE);
    shown.draw();
    shown.app.show_resources();
    shown.request = shown.app.capture_viewport_request(2, None).unwrap();
    let texts = |frame: &NativePageFrame| frame.shown.texts.iter().map(|text| text.text.as_str()).collect::<Vec<_>>().join(" ");
    shown.draw();
    shown.page.script_report = None;
    shown.run("console.log('spoken')");
    assert!(texts(&shown.draw().0).contains("spoken"));

    let mut shown = Shown::new(PAGE);
    shown.request.scroll_fragment = Some(("list".into(), None));
    let (first, one) = shown.draw();
    let (second, other) = shown.draw();
    assert!(first.fragment_scroll.is_some() && second.fragment_scroll.is_some());
    assert!(!Arc::ptr_eq(&one, &other));

    let mut shown = Shown::new(PAGE);
    shown.request.verify_password_paint(&mut shown.page, &shown.signal).unwrap();
    let one = shown.page.layout.clone().unwrap();
    shown.request.verify_password_paint(&mut shown.page, &shown.signal).unwrap();
    assert!(!Arc::ptr_eq(&one, shown.page.layout.as_ref().unwrap()));

    let mut shown = Shown::new(PAGE);
    shown.app.open_inspector();
    shown.request = shown.app.capture_viewport_request(2, None).unwrap();
    assert!(shown.request.inspection.is_some());
    let (_, one) = shown.draw();
    let (_, other) = shown.draw();
    // It shows the styles of the selected element, which only a layout gives.
    assert!(!Arc::ptr_eq(&one, &other));
}

#[test]
fn a_page_that_opens_is_laid_out_once() {
    let mut shown = Shown::new(PAGE);
    let (first, layout) = shown.draw();
    let mut ready = vec![first.ready];
    loop {
        let more = shown.page.turn().poll_native_startup().is_some();
        if !more { shown.page.turn().finish_loading(); }
        let (frame, again) = shown.draw();
        assert!(Arc::ptr_eq(&layout, &again), "{ready:?}");
        assert!(Arc::ptr_eq(&first.shown.texts, &frame.shown.texts));
        ready.push(frame.ready);
        if !more && frame.ready == Some("complete") { break; }
        assert!(ready.len() < 20, "{ready:?}");
    }
    // A listener of the page that changes it gets its layout.
    let mut shown = Shown::new(PAGE);
    shown.run("document.addEventListener('DOMContentLoaded',function(){document.getElementById('box').style.height='70px'})");
    let (_, layout) = shown.draw();
    while shown.page.turn().poll_native_startup().is_some() {}
    let (_, changed) = shown.draw();
    assert!(!Arc::ptr_eq(&layout, &changed));
    assert_eq!(changed.border_rects[shown.node("box")].unwrap().height, 70);
}
