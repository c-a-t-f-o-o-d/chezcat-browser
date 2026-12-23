//! A real page copies its own document and reads the copy after user input.
use super::*;
#[test]
fn loaded_document_clone_actual_app_typed_value_article_pixels_editor_and_link(){
    struct Fixture(PathBuf);
    impl Drop for Fixture {fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
    let file=Fixture(std::env::temp_dir().join(format!("chezcat-loaded-document-clone-{}.html",std::process::id())));
    std::fs::write(&file.0,r#"<!doctype html><html><head><title>Copy page</title><style>body{margin:0;background:white}#field{position:absolute;left:10px;top:10px;width:140px;height:30px}#run{position:absolute;left:10px;top:65px;width:140px;height:30px}#bound{position:absolute;left:10px;top:120px;display:block;width:300px;height:30px;background:#eeeeee}#go{position:absolute;left:260px;top:10px;display:block;width:100px;height:30px;background:#2040e0}#story{position:absolute;left:10px;top:200px}</style></head><body><input id=field value=seed><button id=run type=button>Read copy</button><div id=bound></div><div id=story><p class=text>Article body</p><template id=extra><b>Extra</b></template><nav>Menu</nav></div><a id=go href=#end>Continue</a><div id=end></div><script id=code>
window.runs=(window.runs||0)+1;var bound=document.getElementById('bound'),field=document.getElementById('field'),count=document.getElementsByTagName('*').length;
document.getElementById('run').onclick=function(event){if(!event.isTrusted)throw 'native trusted callback';Promise.resolve().then(function(){
var copy=document.cloneNode(true),story=copy.getElementById('story');if(copy===document||copy.defaultView!==null||copy.URL!==document.URL||copy.baseURI!==document.baseURI||copy.querySelectorAll('*').length!==count||copy.querySelector('style').textContent!==document.querySelector('style').textContent)throw 'copied document';
for(var item of [copy.getElementById('code'),story.querySelector('nav')])item.parentNode.removeChild(item);if(copy.scripts!==undefined&&copy.scripts.length)throw 'copied script list';if(story.textContent.trim()!=='Article body'||document.querySelector('nav').textContent!=='Menu'||!document.getElementById('code'))throw 'independent trees';
if(document.getElementsByTagName('*').length!==count||window.runs!==1)throw 'source page unchanged';var typed=document.importNode(copy.getElementById('field'),true).value;if(typed!==field.value||typed.indexOf('edited')<0)throw 'typed value '+typed;
bound.appendChild(document.importNode(story.querySelector('.text').firstChild,true));bound.appendChild(document.importNode(copy.getElementById('extra').content,true));bound.style.backgroundColor='#123456';document.title='Copy page active';});};document.title='Copy page ready';
</script></body></html>"#).unwrap();
    let mut app=App::new();app.resize(480,320);app.set_javascript_enabled(true);app.open(&file.0);
    assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    assert_eq!(app.document.title,"Copy page ready","{}",app.scripting.as_ref().unwrap().report());
    let id=|app:&App,name:&str|(0..app.document.nodes.len()).find(|&node|app.document.attr(node,"id")==Some(name)).unwrap();
    let field=id(&app,"field");let run=id(&app,"run");let go=id(&app,"go");let bound=id(&app,"bound");
    let click=|app:&mut App,node|{let rect=app.page.controls.iter().find(|rect|rect.node==node).unwrap();let (x,y)=(rect.x+10,app.content_top()+rect.y+10-app.scroll);app.pointer_down(x,y,false);app.pointer_up(x,y);};
    let label=|app:&App|{let rect=app.page.border_rects[bound].unwrap();app.page.runs.iter().filter(|run|run.x>=rect.x&&run.x<rect.x+rect.width&&run.y>=rect.y&&run.y<rect.y+rect.height).map(|run|run.text.as_str()).collect::<Vec<_>>().join(" ").split_whitespace().collect::<Vec<_>>().join(" ")};
    let pixel=|app:&mut App|{let row=(app.content_top()+145-app.scroll) as usize;let canvas=app.draw();canvas.pixels[row*canvas.width+300]&0xffffff};
    assert_eq!(label(&app),"","empty output");assert_eq!(pixel(&mut app),0xeeeeee);
    click(&mut app,field);app.paste("edited");
    let value=&app.forms.controls[&field].value;let editing=(value.text(),value.cursor,value.anchor,value.offset);
    click(&mut app,run);
    assert_eq!(app.document.title,"Copy page active","{}",app.scripting.as_ref().unwrap().report());
    assert_eq!(label(&app),"Article body Extra","text and contents from the copy are painted");
    assert_eq!(pixel(&mut app),0x123456,"page style after the copy");
    let value=&app.forms.controls[&field].value;assert_eq!((value.text(),value.cursor,value.anchor,value.offset),editing);
    assert_eq!(app.page.link_node_at(280,20),Some(go));
    let y=app.content_top()+20-app.scroll;let (_,hit)=app.primary_anchor_down(280,y,false);
    let (_,default)=app.release_anchor_pointer(hit,280,y,false,crate::scripting::AnchorMouseInput::default());
    let Some(crate::app::anchor::AnchorDefault::Link(target,_))=default else {panic!("real link")};
    app.open_link_target(target);assert_eq!(app.location.fragment.as_deref(),Some("end"));
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}
