//! Actual App input, validation focus, trusted events and visual recovery.
use super::*;
struct Fixture(std::path::PathBuf);
impl Drop for Fixture { fn drop(&mut self) { let _=std::fs::remove_file(&self.0); } }
fn node(app:&App,id:&str)->usize{(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap()}
fn click(app:&mut App,n:usize){let r=app.page.controls.iter().find(|r|r.node==n).unwrap();let(x,y)=(r.x+r.width/2,app.content_top()+r.y+r.height/2-app.scroll);app.pointer_down(x,y,false);app.pointer_up(x,y);}
#[test]
fn email_url_input_app_actual_edits_validation_focus_submit_and_paint(){
    let file=Fixture(std::env::temp_dir().join(format!("chezcat-app-email-url-{}.html",std::process::id())));
    std::fs::write(&file.0,r#"<!doctype html><style>input,button{display:block}#paint{position:absolute;left:420px;top:160px;width:40px;height:30px;background:#114455}#paint.done{background:#cc2244}</style><form id=form><input id=email type=email name=email required><input id=url type=url name=url value='/relative'><button id=send>Send</button></form><input id=neighbor value=Neighbor><div id=paint></div><script>var form=document.getElementById('form'),email=document.getElementById('email'),url=document.getElementById('url'),invalid=0,inputs=0;form.addEventListener('invalid',function(e){if(!e.isTrusted)throw 'trusted invalid';invalid++;},true);email.oninput=function(e){if(!e.isTrusted)throw 'trusted input';inputs++;};url.oninput=function(e){if(!e.isTrusted)throw 'trusted input';inputs++;};form.onsubmit=function(e){if(!e.isTrusted||email.validity.typeMismatch||url.validity.typeMismatch||email.value!=='ada@example.test'||url.value!=='mailto:help@example.test'||inputs<2||invalid!==3)throw 'actual controls';e.preventDefault();document.getElementById('paint').className='done';document.title='Contact details submitted';};</script>"#).unwrap();
    let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&file.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    let(e,u,b,n)=(node(&app,"email"),node(&app,"url"),node(&app,"send"),node(&app,"neighbor"));let before=app.draw();let location=app.location.clone();let epoch=app.script_epoch;
    assert!(app.forms.controls[&e].editable()&&app.forms.controls[&u].editable());
    app.forms.controls.get_mut(&n).unwrap().value.cursor=3;app.forms.controls.get_mut(&n).unwrap().value.anchor=1;
    click(&mut app,b);assert!(app.failed);assert_eq!(app.status,"Complete the required field: email.");assert!(matches!(app.focus,Focus::Control(node)if node==e));
    for ch in "ada@example.test".chars(){app.text_input(ch);}click(&mut app,b);assert!(app.failed);assert_eq!(app.status,"Enter an absolute URL: url.");assert!(matches!(app.focus,Focus::Control(node)if node==u));
    app.key(0x41,true,false,false);app.paste("mailto:help@example.test");click(&mut app,b);
    assert_eq!(app.document.title,"Contact details submitted");assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    let after=app.draw();let point=(app.content_top()+170)as usize*after.width+430;assert_eq!(after.pixels[point],0xcc2244);assert_ne!(before.pixels[point],after.pixels[point]);
    assert_eq!((app.forms.controls[&n].value.text(),app.forms.controls[&n].value.cursor,app.forms.controls[&n].value.anchor),("Neighbor".into(),3,1));assert_eq!((app.location.clone(),app.script_epoch),(location,epoch));
}
