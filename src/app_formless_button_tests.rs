//! Ownerless form defaults preserve real native click, paint and editor state.
use super::*;
struct Fixture(std::path::PathBuf);
impl Drop for Fixture { fn drop(&mut self) { let _=std::fs::remove_file(&self.0); } }
fn node(app:&App,id:&str)->usize{(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap()}
fn pointer(app:&mut App,n:usize){let r=app.page.controls.iter().find(|r|r.node==n).unwrap();let(x,y)=(r.x+r.width/2,app.content_top()+r.y+r.height/2-app.scroll);app.pointer_down(x,y,false);app.pointer_up(x,y);}
fn fixture(label:&str,control:&str,cancel:bool)->(Fixture,Box<App>){
 let file=Fixture(std::env::temp_dir().join(format!("chezcat-formless-{label}-{}.html",std::process::id())));
 let html=format!(r#"<!doctype html><style>body{{margin:0;background:white}}#paint{{position:absolute;left:20px;top:20px;width:120px;height:32px;background:#114455}}#paint.ready{{background:#228844}}#go{{position:absolute;left:220px;top:20px;width:160px;height:32px}}#neighbor{{position:absolute;left:220px;top:100px;width:180px;height:30px}}</style><body><div id=paint>Control</div>{control}<input id=neighbor value=seed><script>var clicks=0;document.getElementById('go').onclick=function(e){{if(!e.isTrusted)throw 'trusted native click';clicks++;document.getElementById('paint').className='ready';document.title='Formless '+clicks;{}}};</script>"#,if cancel{"e.preventDefault();"}else{""});std::fs::write(&file.0,html).unwrap();let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&file.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);(file,app)
}
#[test]
fn formless_button_actual_app_pointer_finishes_without_error_and_preserves_paint_editor(){
 for(label,markup)in[("auto","<button id=go>Count</button>"),("submit","<button id=go type=submit>Count</button>"),("orphan","<button id=go form=missing>Count</button>"),("input","<input id=go type=submit value=Count>"),("image","<input id=go type=image alt=Count>"),("reset","<button id=go type=reset>Count</button>"),("plain","<button id=go type=button>Count</button>")]{
  let(_file,mut app)=fixture(label,markup,false);let go=node(&app,"go");assert_eq!(app.forms.controls[&go].owner,None);let neighbor=node(&app,"neighbor");app.forms.script_set_value(neighbor,"edited neighbor").unwrap();let e=&mut app.forms.controls.get_mut(&neighbor).unwrap().value;e.cursor=5;e.anchor=2;e.offset=1;let before=(app.raw.clone(),app.location.clone(),app.script_epoch,app.scroll);let count=app.forms.controls.len();let first=app.draw();assert_eq!(first.pixels[(app.content_top()+40)as usize*first.width+110],0x114455);
  for round in 1..=2{pointer(&mut app,go);assert!(!app.failed&&!app.is_loading(),"{label}: {}",app.status);assert_eq!(app.document.title,format!("Formless {round}"));assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());let paint=app.draw();assert_eq!(paint.pixels[(app.content_top()+40)as usize*paint.width+110],0x228844);let e=&app.forms.controls[&neighbor].value;assert_eq!((e.text(),e.cursor,e.anchor,e.offset),("edited neighbor".into(),5,2,1));assert_eq!(app.forms.controls.len(),count);assert_eq!(app.forms.controls[&go].owner,None);assert_eq!((app.raw.clone(),app.location.clone(),app.script_epoch,app.scroll),before);}
 }
}
#[test]
fn formless_button_actual_app_cancelled_and_disabled_clicks_keep_their_guards(){
 let(_file,mut app)=fixture("cancelled","<button id=go>Cancel</button>",true);let go=node(&app,"go");pointer(&mut app,go);assert!(!app.failed&&!app.is_loading());assert_eq!(app.document.title,"Formless 1");assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
 let(_file,mut app)=fixture("disabled","<button id=go disabled>Disabled</button>",false);let go=node(&app,"go");let title=app.document.title.clone();pointer(&mut app,go);assert_eq!(app.document.title,title);assert!(!app.failed&&!app.is_loading());assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
}
#[test]
fn formless_button_actual_app_associated_submit_keeps_form_dispatch(){
 let(_file,mut app)=fixture("associated","<form id=f><button id=go name=send value=yes>Submit</button></form>",false);let owner=node(&app,"f");let go=node(&app,"go");assert_eq!(app.forms.controls[&go].owner,Some(owner));let result=app.scripting.as_mut().unwrap().console_eval(&mut app.document,&mut app.forms,"document.getElementById('f').onsubmit=function(e){if(!e.isTrusted)throw 'native submit';e.preventDefault();document.title='Owned form submitted';};");assert_eq!(result.errors,0);pointer(&mut app,go);assert_eq!(app.document.title,"Owned form submitted");assert!(!app.failed&&!app.is_loading());assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
}
