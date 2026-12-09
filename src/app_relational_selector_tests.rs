//! Real pointer/checkbox/script mutations update relational styles and pixels.
use super::*;
#[test]
fn relational_selectors_actual_app_follow_checked_hover_and_dom_mutation(){
 struct Fixture(PathBuf);impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
 let file=Fixture(std::env::temp_dir().join(format!("chezcat-relational-app-{}.html",std::process::id())));
 std::fs::write(&file.0,r#"<!doctype html><html><head><title>Ready</title><style>
html,body{margin:0;background:#fff}#panel{position:absolute;left:20px;top:60px;width:240px;height:100px;background:#e03040}#panel:has(>input:checked){background:#20a040}#panel:has(>span.changed){background:#2040e0;color:#2040e0}#panel:has(>a:hover){height:120px}#check{position:absolute;left:10px;top:10px}#link{position:absolute;left:180px;top:10px;display:block;width:40px;height:20px;background:#ddd}#run{position:absolute;left:300px;top:60px;width:140px;height:32px}
</style></head><body><div id=panel><input id=check type=checkbox><a id=link href=#destination></a><span id=marker></span></div><button id=run type=button>Change</button><div id=destination></div><script>
var panel=document.getElementById('panel'),check=document.getElementById('check');check.onchange=function(e){if(!e.isTrusted||!panel.matches(':has(>input:checked)'))throw 'actual checkbox selector';document.title='Checked';};
document.getElementById('run').onclick=function(e){if(!e.isTrusted)throw 'native button';document.getElementById('marker').setAttribute('class','changed');if(panel.querySelector(':scope > span.changed')!==document.getElementById('marker')||getComputedStyle(panel).color!=='rgb(32, 64, 224)')throw 'live relational style';document.title='Changed';};
</script></body></html>"#).unwrap();
 let mut app=App::new();app.resize(640,400);app.set_javascript_enabled(true);app.open(&file.0);assert!(!app.failed&&!app.is_loading(),"{}",app.status);
 let id=|app:&App,name:&str|(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(name)).unwrap();
 let pixel=|app:&App|{let canvas=app.draw();canvas.pixels[(app.content_top()+145-app.scroll) as usize*canvas.width+35]&0xffffff};
 assert_eq!(pixel(&app),0xe03040);
 let check=id(&app,"check");let c=app.page.controls.iter().find(|c|c.node==check).unwrap();let(x,y)=(c.x+5,app.content_top()+c.y+5-app.scroll);app.pointer_down(x,y,false);app.pointer_up(x,y);
 assert_eq!(app.document.title,"Checked","{}",app.scripting.as_ref().unwrap().report());assert_eq!(pixel(&app),0x20a040);
 let panel=id(&app,"panel");assert_eq!(app.page.border_rects[panel].unwrap().height,100);
 let y=app.content_top()+80-app.scroll;app.pointer_move(210,y,false);assert_eq!(app.page.border_rects[panel].unwrap().height,120);
 app.pointer_move(500,app.content_top()+180,false);assert_eq!(app.page.border_rects[panel].unwrap().height,100);
 let run=id(&app,"run");let c=app.page.controls.iter().find(|c|c.node==run).unwrap();let(x,y)=(c.x+8,app.content_top()+c.y+8-app.scroll);app.pointer_down(x,y,false);app.pointer_up(x,y);
 assert_eq!(app.document.title,"Changed","{}",app.scripting.as_ref().unwrap().report());assert_eq!(pixel(&app),0x2040e0);
 let link=id(&app,"link");assert_eq!(app.page.link_node_at(210,80),Some(link));let y=app.content_top()+80-app.scroll;app.pointer_down(210,y,false);app.pointer_up(210,y);assert_eq!(app.location.fragment.as_deref(), Some("destination"));
 assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}
