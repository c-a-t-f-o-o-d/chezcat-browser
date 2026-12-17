//! Native application selection followed by real text replacement.
use super::*;
#[test]
fn control_range_text_actual_app_replaces_then_real_native_typing() {
 struct Fixture(PathBuf);impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
 let file=Fixture(std::env::temp_dir().join(format!("chezcat-control-range-text-{}.html",std::process::id())));
 std::fs::write(&file.0,r#"<!doctype html><title>Native replacement widget</title><style>input,textarea{display:block;width:260px;height:50px;margin:20px}</style><input id=x name=x value=ABCD><textarea id=a name=a>ABCD</textarea><input id=neighbor value=keep><p id=result>Waiting</p><script>
 var x=document.getElementById('x'),a=document.getElementById('a');function choose(e){if(!e.isTrusted)throw 'trusted click';this.setRangeText('Z',1,3,'select');if(this.value!=='AZD'||this.selectionStart!==1||this.selectionEnd!==2)throw 'script replacement';document.getElementById('result').textContent=this.id+' selected replacement';}x.onclick=choose;a.onclick=choose;function edited(e){if(!e.isTrusted||this.value!=='A!D')throw 'native replacement input';document.getElementById('result').textContent=this.id+' typed';}x.oninput=edited;a.oninput=edited;
 </script>"#).unwrap();
 let mut app=App::new();app.resize(800,600);app.set_javascript_enabled(true);app.open(&file.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);
 for id in ["x","a"] {
  let node=(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap();let rect=app.page.controls.iter().find(|c|c.node==node).unwrap();let(x,y)=(rect.x+20,rect.y+20+app.content_top()-app.scroll);
  app.pointer_down(x,y,false);app.pointer_up(x,y);assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());assert_eq!(app.forms.controls[&node].value.text(),"AZD");assert_eq!((app.forms.controls[&node].value.anchor,app.forms.controls[&node].value.cursor),(1,2));
  app.text_input('!');assert_eq!(app.forms.controls[&node].value.text(),"A!D");assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());let _=app.draw();
 }
 let neighbor=(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some("neighbor")).unwrap();assert_eq!(app.forms.controls[&neighbor].value.text(),"keep");assert!(app.page.runs.iter().any(|r|r.text.contains("typed")));
}
#[test]
fn control_direction_actual_app_restores_active_caret_then_native_replacement() {
 struct Fixture(PathBuf);impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
 let file=Fixture(std::env::temp_dir().join(format!("chezcat-control-direction-{}.html",std::process::id())));
 std::fs::write(&file.0,r#"<!doctype html><title>Substring selection widget</title><style>input,textarea{display:block;width:260px;height:50px;margin:20px}</style><input id=x name=x value=ABCD><textarea id=a name=a>ABCD</textarea><input id=neighbor value=keep><p id=result>Waiting</p><script>
 var x=document.getElementById('x'),a=document.getElementById('a'),events=0;function choose(e){if(!e.isTrusted)throw 'trusted click';this.setSelectionRange(1,3,'backward');var saved=this.selectionDirection;if(saved!=='backward')throw 'direction read';this.selectionDirection='forward';if(this.selectionDirection!=='forward')throw 'direction write';this.selectionDirection=saved;document.getElementById('result').textContent=this.id+' selected '+this.selectionStart+':'+this.selectionEnd;}x.onclick=choose;a.onclick=choose;document.addEventListener('select',function(e){if(!e.isTrusted||!e.bubbles||e.cancelable)throw 'select flags';events++;});function edited(e){if(!e.isTrusted||this.value!=='AZD')throw 'native substring replacement';document.getElementById('result').textContent=this.id+' replaced';}x.oninput=edited;a.oninput=edited;
 </script>"#).unwrap();
 let mut app=App::new();app.resize(800,600);app.set_javascript_enabled(true);app.open(&file.0);
 assert!(!app.failed&&!app.is_loading(),"{}",app.status);
 for id in ["x","a"] {
  let node=(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap();
  let rect=app.page.controls.iter().find(|c|c.node==node).unwrap();let(x,y)=(rect.x+20,rect.y+20+app.content_top()-app.scroll);
  app.pointer_down(x,y,false);app.pointer_up(x,y);
  assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
  assert_eq!(app.forms.controls[&node].value.range(),1..3);assert_eq!((app.forms.controls[&node].value.anchor,app.forms.controls[&node].value.cursor),(3,1));
  app.text_input('Z');assert_eq!(app.forms.controls[&node].value.text(),"AZD");
  assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());let _=app.draw();
 }
 let neighbor=(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some("neighbor")).unwrap();assert_eq!(app.forms.controls[&neighbor].value.text(),"keep");
 assert!(app.page.runs.iter().any(|r|r.text.contains("replaced")));
}
#[test]
fn control_endpoint_actual_app_restore_then_native_substring_replacement() {
 struct Fixture(PathBuf);impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
 let file=Fixture(std::env::temp_dir().join(format!("chezcat-control-endpoint-{}.html",std::process::id())));
 std::fs::write(&file.0,r#"<!doctype html><title>Substring selection widget</title><style>input,textarea{display:block;width:260px;height:50px;margin:20px}</style><input id=x name=x value=ABCD><textarea id=a name=a>ABCD</textarea><input id=neighbor value=keep><p id=result>Waiting</p><script>
 var x=document.getElementById('x'),a=document.getElementById('a'),events=0;function choose(e){if(!e.isTrusted)throw 'trusted click';this.selectionStart=1;this.selectionEnd=3;document.getElementById('result').textContent=this.id+' selected '+this.selectionStart+':'+this.selectionEnd;}x.onclick=choose;a.onclick=choose;document.addEventListener('select',function(e){if(!e.isTrusted||!e.bubbles||e.cancelable)throw 'select flags';events++;});function edited(e){if(!e.isTrusted||this.value!=='AZD')throw 'native substring replacement';document.getElementById('result').textContent=this.id+' replaced';}x.oninput=edited;a.oninput=edited;
 </script>"#).unwrap();
 let mut app=App::new();app.resize(800,600);app.set_javascript_enabled(true);app.open(&file.0);
 assert!(!app.failed&&!app.is_loading(),"{}",app.status);
 for id in ["x","a"] {
  let node=(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap();
  let rect=app.page.controls.iter().find(|c|c.node==node).unwrap();let(x,y)=(rect.x+20,rect.y+20+app.content_top()-app.scroll);
  app.pointer_down(x,y,false);app.pointer_up(x,y);
  assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
  assert_eq!(app.forms.controls[&node].value.range(),1..3);
  app.text_input('Z');assert_eq!(app.forms.controls[&node].value.text(),"AZD");
  assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());let _=app.draw();
 }
 let neighbor=(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some("neighbor")).unwrap();assert_eq!(app.forms.controls[&neighbor].value.text(),"keep");
 assert!(app.page.runs.iter().any(|r|r.text.contains("replaced")));
}
#[test]
fn control_range_actual_app_pointer_select_then_native_substring_replacement() {
 struct Fixture(PathBuf);impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
 let file=Fixture(std::env::temp_dir().join(format!("chezcat-control-range-{}.html",std::process::id())));
 std::fs::write(&file.0,r#"<!doctype html><title>Substring selection widget</title><style>input,textarea{display:block;width:260px;height:50px;margin:20px}</style><input id=x name=x value=ABCD><textarea id=a name=a>ABCD</textarea><input id=neighbor value=keep><p id=result>Waiting</p><script>
 var x=document.getElementById('x'),a=document.getElementById('a'),events=0;function choose(e){if(!e.isTrusted)throw 'trusted click';this.setSelectionRange(1,3);document.getElementById('result').textContent=this.id+' selected '+this.selectionStart+':'+this.selectionEnd;}x.onclick=choose;a.onclick=choose;document.addEventListener('select',function(e){if(!e.isTrusted||!e.bubbles||e.cancelable)throw 'select flags';events++;});function edited(e){if(!e.isTrusted||this.value!=='AZD')throw 'native substring replacement';document.getElementById('result').textContent=this.id+' replaced';}x.oninput=edited;a.oninput=edited;
 </script>"#).unwrap();
 let mut app=App::new();app.resize(800,600);app.set_javascript_enabled(true);app.open(&file.0);
 assert!(!app.failed&&!app.is_loading(),"{}",app.status);
 for id in ["x","a"] {
  let node=(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap();
  let rect=app.page.controls.iter().find(|c|c.node==node).unwrap();let(x,y)=(rect.x+20,rect.y+20+app.content_top()-app.scroll);
  app.pointer_down(x,y,false);app.pointer_up(x,y);
  assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
  assert_eq!(app.forms.controls[&node].value.range(),1..3);
  app.text_input('Z');assert_eq!(app.forms.controls[&node].value.text(),"AZD");
  assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());let _=app.draw();
 }
 let neighbor=(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some("neighbor")).unwrap();assert_eq!(app.forms.controls[&neighbor].value.text(),"keep");
 assert!(app.page.runs.iter().any(|r|r.text.contains("replaced")));
}
#[test]
fn control_select_actual_app_pointer_select_then_native_replacement() {
 struct Fixture(PathBuf); impl Drop for Fixture {fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
 let file=Fixture(std::env::temp_dir().join(format!("chezcat-control-select-{}.html",std::process::id())));
 std::fs::write(&file.0,r#"<!doctype html><title>Select widget</title><style>input,textarea{display:block;width:260px;height:50px;margin:20px}</style><input id=x name=x value='Replace input'><textarea id=a name=a>Replace area</textarea><input id=neighbor value=keep><p id=result>Waiting</p><script>
 var x=document.getElementById('x'),a=document.getElementById('a'),events=0;
 function choose(e){if(!e.isTrusted)throw 'trusted click';this.select();}
 x.onclick=choose;a.onclick=choose;
 function selected(e){if(!e.isTrusted||!e.bubbles||e.cancelable)throw 'select flags';events++;}
 document.addEventListener('select',selected);
 function edited(e){if(!e.isTrusted||this.value!=='Z')throw 'native replacement';document.getElementById('result').textContent=this.id+' replaced';}
 x.oninput=edited;a.oninput=edited;
 </script>"#).unwrap();
 let mut app=App::new();app.resize(800,600);app.set_javascript_enabled(true);app.open(&file.0);
 assert!(!app.failed&&!app.is_loading(),"{}",app.status);
 for id in ["x","a"] {
  let node=(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap();
  let rect=app.page.controls.iter().find(|c|c.node==node).unwrap();let (x,y)=(rect.x+20,rect.y+20+app.content_top()-app.scroll);
  app.pointer_down(x,y,false);app.pointer_up(x,y);
  assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
  assert_eq!(app.forms.controls[&node].value.range(),0..app.forms.controls[&node].value.chars.len());
  app.text_input('Z');assert_eq!(app.forms.controls[&node].value.text(),"Z");
  assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
  let _=app.draw();
 }
 let neighbor=(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some("neighbor")).unwrap();assert_eq!(app.forms.controls[&neighbor].value.text(),"keep");
 assert!(app.page.runs.iter().any(|r|r.text.contains("replaced")));
}
