//! Actual App consumers of ordinary template children and separate contents.
use super::*;
#[test]
fn template_host_children_actual_app_contents_selectors_pixels_editor_and_link(){
    struct Fixture(PathBuf);
    impl Drop for Fixture {fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
    let file=Fixture(std::env::temp_dir().join(format!("chezcat-template-host-children-{}.html",std::process::id())));
    std::fs::write(&file.0,r#"<!doctype html><html><head><title>Template hosts</title><style>body{margin:0;background:white}#field{position:absolute;left:10px;top:10px;width:140px;height:30px}#run{position:absolute;left:10px;top:65px;width:140px;height:30px}#bound{position:absolute;left:10px;top:120px;display:block;width:300px;height:30px;background:#eeeeee}#bound:has(> template > .note){background:#123456}#go{position:absolute;left:260px;top:10px;display:block;width:100px;height:30px;background:#2040e0}</style></head><body><input id=field value=seed><button id=run type=button>Use template</button><div id=bound><template id=card><b id=inside class=item>Contents shown</b><template><i>Deep</i></template></template></div><a id=go href=#end>Continue</a><div id=end></div><script>
var bound=document.getElementById('bound'),host=document.getElementById('card'),content=host.content,inside=content.firstChild,nested=content.lastChild,note=document.createElement('em');note.className='note';note.textContent='Ordinary hidden';
if(host.childNodes.length!==0||document.getElementById('inside')!==null)throw 'parsed contents stay separate';
document.getElementById('run').onclick=function(event){if(!event.isTrusted)throw 'native trusted callback';Promise.resolve().then(function(){
var target=document.implementation.createHTMLDocument('target');host.appendChild(note);if(target.adoptNode(host)!==host||bound.firstChild!==null)throw 'removed by adoption';
if(host.content!==content||content.firstChild!==inside||content.ownerDocument===target||nested.content.ownerDocument!==content.ownerDocument||content.ownerDocument!==target.createElement('template').content.ownerDocument)throw 'contents follow the destination owner';
bound.appendChild(host);if(host.ownerDocument!==document||content.ownerDocument!==document.createElement('template').content.ownerDocument||host.firstChild!==note||!note.isConnected||inside.isConnected)throw 'host returns with both trees';
bound.appendChild(document.importNode(content,true).firstChild);if(document.querySelector('template > .note')!==note||document.getElementsByClassName('item').length!==1)throw 'selectors see ordinary children and the copy';
var sheet=document.createElement('style'),end=document.getElementById('end');sheet.textContent='#end{color:rgb(1, 2, 3)}';host.appendChild(sheet);if(getComputedStyle(end).color!=='rgb(1, 2, 3)')throw 'ordinary sheet applies';host.removeChild(sheet);if(getComputedStyle(end).color==='rgb(1, 2, 3)')throw 'removed sheet';
document.title='Template host children active';});};document.title='Template host children ready';
</script></body></html>"#).unwrap();
    let mut app=App::new();app.resize(480,320);app.set_javascript_enabled(true);app.open(&file.0);
    assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    assert_eq!(app.document.title,"Template host children ready","{}",app.scripting.as_ref().unwrap().report());
    let id=|app:&App,name:&str|(0..app.document.nodes.len()).find(|&node|app.document.attr(node,"id")==Some(name)).unwrap();
    let field=id(&app,"field");let run=id(&app,"run");let go=id(&app,"go");let bound=id(&app,"bound");
    let click=|app:&mut App,node|{let rect=app.page.controls.iter().find(|rect|rect.node==node).unwrap();let (x,y)=(rect.x+10,app.content_top()+rect.y+10-app.scroll);app.pointer_down(x,y,false);app.pointer_up(x,y);};
    let label=|app:&App|{let rect=app.page.border_rects[bound].unwrap();app.page.runs.iter().filter(|run|run.x>=rect.x&&run.x<rect.x+rect.width&&run.y>=rect.y&&run.y<rect.y+rect.height).map(|run|run.text.as_str()).collect::<Vec<_>>().join(" ").split_whitespace().collect::<Vec<_>>().join(" ")};
    let pixel=|app:&mut App|{let row=(app.content_top()+145-app.scroll) as usize;let canvas=app.draw();canvas.pixels[row*canvas.width+300]&0xffffff};
    assert_eq!(label(&app),"","template contents have no boxes");assert_eq!(pixel(&mut app),0xeeeeee);
    click(&mut app,field);app.paste("edited");
    let value=&app.forms.controls[&field].value;let editing=(value.text(),value.cursor,value.anchor,value.offset);
    click(&mut app,run);
    assert_eq!(app.document.title,"Template host children active","{}",app.scripting.as_ref().unwrap().report());
    assert_eq!(label(&app),"Contents shown","only the copied contents are painted");
    assert_eq!(pixel(&mut app),0x123456,"relational style follows the ordinary child");
    let value=&app.forms.controls[&field].value;assert_eq!((value.text(),value.cursor,value.anchor,value.offset),editing);
    assert_eq!(app.page.link_node_at(280,20),Some(go));
    let y=app.content_top()+20-app.scroll;let (_,hit)=app.primary_anchor_down(280,y,false);
    let (_,default)=app.release_anchor_pointer(hit,280,y,false,crate::scripting::AnchorMouseInput::default());
    let Some(crate::app::anchor::AnchorDefault::Link(target,_))=default else {panic!("real link")};
    app.open_link_target(target);assert_eq!(app.location.fragment.as_deref(),Some("end"));
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}
