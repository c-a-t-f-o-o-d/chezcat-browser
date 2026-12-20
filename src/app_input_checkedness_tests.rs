//! Canceled native radio activation restores selection without an IDL write.
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

fn id(app: &App, name: &str) -> usize {
    (0..app.document.nodes.len())
        .find(|&node| app.document.attr(node, "id") == Some(name))
        .unwrap()
}

#[test]
fn input_checkedness_actual_app_canceled_peer_keeps_previous_pristine_and_author_changes() {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let fixture = Fixture(std::env::temp_dir().join(format!(
        "chezcat-radio-checkedness-{}-{}.html",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )));
    std::fs::write(&fixture.0, r#"<!doctype html><html><head><title>Radio ready</title></head><body>
<form><input id=neighbor value=seed><input id=first type=radio name=choice value=one checked><input id=peer type=radio name=choice value=two><input id=other type=checkbox value=keep></form>
<script>
var first=document.getElementById('first'),peer=document.getElementById('peer'),other=document.getElementById('other');
peer.onclick=function(event){
 if(!event.isTrusted||!peer.checked||first.checked)throw 'native radio preactivation';
 other.checked=true;event.preventDefault();document.title='Radio canceled';
};
</script></body></html>"#).unwrap();
    let mut app = App::new();
    app.resize(640, 480);
    app.set_javascript_enabled(true);
    app.open(&fixture.0);
    assert!(!app.failed && !app.is_loading(), "{}", app.status);
    let first = id(&app, "first");
    let peer = id(&app, "peer");
    let other = id(&app, "other");
    let neighbor = id(&app, "neighbor");
    app.forms
        .script_set_value(neighbor, "edited neighbor")
        .unwrap();
    let value = &mut app.forms.controls.get_mut(&neighbor).unwrap().value;
    value.cursor = 2;
    value.anchor = 5;
    value.offset = 1;
    let before = (
        value.chars.clone(),
        value.cursor,
        value.anchor,
        value.offset,
    );
    assert!(!app.forms.controls[&first].dirty_checked);
    app.activate_control(peer);
    assert_eq!(app.document.title, "Radio canceled");
    let page = app.scripting.as_ref().unwrap();
    assert_eq!(page.error_count(), 0, "{}", page.report());
    assert!(app.forms.controls[&first].checked);
    assert!(
        !app.forms.controls[&first].dirty_checked,
        "default rollback must not simulate an IDL setter"
    );
    assert!(!app.forms.controls[&peer].checked);
    assert!(
        app.forms.controls[&other].checked && app.forms.controls[&other].dirty_checked,
        "author change to another control was rolled back"
    );
    let outcome=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,r#"
        first.removeAttribute('checked');
        if(first.checked||!other.checked||peer.checked)throw 'canceled activation dirtied the previous radio';
    "#);
    assert_eq!(
        outcome.errors,
        0,
        "{}",
        app.scripting.as_ref().unwrap().report()
    );
    let value = &app.forms.controls[&neighbor].value;
    assert_eq!(
        (
            value.chars.clone(),
            value.cursor,
            value.anchor,
            value.offset
        ),
        before
    );
    assert!(!app.scripting.as_ref().unwrap().has_navigation_request());
}

#[test]
fn input_indeterminate_actual_app_cancellation_restores_flags_and_success_dispatches_changes() {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) { let _ = std::fs::remove_file(&self.0); }
    }
    let fixture = Fixture(std::env::temp_dir().join(format!(
        "chezcat-mixed-checkbox-{}-{}.html", std::process::id(), NEXT.fetch_add(1,Ordering::Relaxed)
    )));
    std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Mixed ready</title></head><body>
<form id=f><input id=neighbor value=seed><input id=box type=checkbox><input id=other type=checkbox></form>
<script>
var box=document.getElementById('box'),other=document.getElementById('other'),round=0,events='';
box.indeterminate=true;
box.onclick=function(e){
 if(!e.isTrusted||box.indeterminate||!box.checked)throw 'native preactivation';
 events+='click;';
 if(round++===0){other.checked=true;other.indeterminate=true;e.preventDefault();document.title='Mixed canceled';}
 else document.title='Mixed accepted';
};
box.oninput=function(){events+='input;';};box.onchange=function(){events+='change;';};
</script></body></html>"#).unwrap();
    let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&fixture.0);
    assert!(!app.failed && !app.is_loading(),"{}",app.status);
    let (box_node,other,neighbor)=(id(&app,"box"),id(&app,"other"),id(&app,"neighbor"));
    app.forms.script_set_value(neighbor,"edited neighbor").unwrap();
    let before={let value=&mut app.forms.controls.get_mut(&neighbor).unwrap().value;value.cursor=2;value.anchor=5;value.offset=1;(value.chars.clone(),value.cursor,value.anchor,value.offset)};
    app.activate_control(box_node);
    assert_eq!(app.document.title,"Mixed canceled");
    assert!(!app.forms.controls[&box_node].checked);
    assert!(app.forms.controls[&box_node].indeterminate);
    assert!(app.forms.controls[&other].checked && app.forms.controls[&other].indeterminate);
    let value=&app.forms.controls[&neighbor].value;
    assert_eq!((value.chars.clone(),value.cursor,value.anchor,value.offset),before);
    app.activate_control(box_node);
    assert_eq!(app.document.title,"Mixed accepted");
    assert!(app.forms.controls[&box_node].checked && !app.forms.controls[&box_node].indeterminate);
    let result=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,r#"
        if(events!=='click;click;input;change;')throw 'native event order';
        box.indeterminate=true;document.getElementById('f').reset();
        if(!box.indeterminate||box.checked)throw 'reset retains mixed flag';
        if(box.cloneNode(true).indeterminate!==false||!box.indeterminate)throw 'clone fresh flag';
    "#);
    let page=app.scripting.as_ref().unwrap();
    assert_eq!(result.errors,0,"{}",page.report());assert_eq!(page.error_count(),0,"{}",page.report());
    assert!(!page.has_navigation_request());
}

#[test]
fn checkable_values_stay_out_of_generic_captions_during_app_use() {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) { let _ = std::fs::remove_file(&self.0); }
    }
    let fixture = Fixture(std::env::temp_dir().join(format!(
        "chezcat-checkable-caption-{}-{}.html", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)
    )));
    std::fs::write(&fixture.0, r#"<!doctype html><title>Checkable ready</title><form id=f action='/submit'>
<input id=parsed type=checkbox name=parsed value=parsedsecret checked>
<input id=radio type=radio name=choice value=radiosecret checked>
<input id=transition name=changed value=transitionsecret><div id=host></div></form>
<script>
var f=document.getElementById('f'), created=document.createElement('input');
created.id='created';created.type='checkbox';created.name='created';created.value='createdsecret';f.appendChild(created);
var transition=document.getElementById('transition');transition.type='radio';
var clone=document.getElementById('parsed').cloneNode(true);clone.id='clone';clone.name='copy';f.appendChild(clone);
</script>"#).unwrap();
    let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&fixture.0);
    assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    let page=app.scripting.as_ref().unwrap();
    assert_eq!(page.error_count(),0,"{}",page.report());
    for name in ["parsed","radio","transition","created","clone"] {
        let node=id(&app,name);
        let control=&app.forms.controls[&node];
        assert!(matches!(control.kind,Kind::Checkbox|Kind::Radio),"{name}");
        assert!(control.caption.is_empty(),"{name} retained a redundant checkable value caption");
    }
    app.activate_control(id(&app,"created"));
    app.activate_control(id(&app,"transition"));
    assert!(app.forms.controls[&id(&app,"created")].checked);
    assert!(app.forms.controls[&id(&app,"transition")].checked);
    let current=crate::navigation::address("http://fixture.test/start",&crate::navigation::Location::home()).unwrap();
    let request=app.forms.submit_request(&app.document,id(&app,"f"),None,&current,&current).unwrap();
    let query=request.location.url.unwrap().query.unwrap();
    for value in ["parsed=parsedsecret","choice=radiosecret","changed=transitionsecret","created=createdsecret","copy=parsedsecret"] {
        assert!(query.contains(value),"missing {value} in {query}");
    }
}
