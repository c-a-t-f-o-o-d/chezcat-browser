//! Actual App XML record binding through imported HTML data.
use super::*;
#[test]
fn document_children_actual_app_xml_root_replacement_jobs_pixels_editor_and_link(){
    struct Fixture(PathBuf);
    impl Drop for Fixture {fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
    let file=Fixture(std::env::temp_dir().join(format!("chezcat-document-children-{}.html",std::process::id())));
    std::fs::write(&file.0,r#"<html><head><style>body{margin:0;background:white}#field{position:absolute;left:10px;top:10px;width:140px;height:30px}#run{position:absolute;left:10px;top:65px;width:140px;height:30px}#bound{position:absolute;left:10px;top:120px;display:block;width:220px;height:30px;background:#eeeeee}#go{position:absolute;left:260px;top:10px;display:block;width:100px;height:30px;background:#2040e0}</style></head><body><input id=field value=seed><button id=run type=button>Update units</button><span id=bound>seed</span><a id=go href=#end>Continue</a><div id=end></div><script>
var root=document.getElementById('bound'),copied=null,xml=null;root.textContent='';
var observer=new MutationObserver(function(records){if(records.length!==1||records[0].target!==root||records[0].addedNodes[0]!==copied||copied.ownerDocument!==document||copied.prefix!=='h'||copied.localName!=='span'||copied.tagName!=='H:SPAN'||copied.textContent!=='Native document root active'||!(xml instanceof XMLDocument)||xml.defaultView!==null||xml.body!==null||xml.documentElement.ownerDocument!==xml)throw 'actual XML binding and import';root.style.backgroundColor='#123456';document.title='Document children active';});observer.observe(root,{childList:true});
document.getElementById('run').onclick=function(event){if(!event.isTrusted)throw 'native trusted callback';Promise.resolve().then(function(){xml=document.implementation.createDocument('urn:original','p:Mixed',null);var text=xml.createTextNode('Native document root active');var oldRoot=xml.documentElement,newRoot=xml.createElementNS('urn:original','p:Mixed'),donor=xml.createDocumentFragment(),watch=new MutationObserver(function(){});watch.observe(xml,{childList:true});newRoot.appendChild(text);donor.appendChild(newRoot);xml.replaceChild(donor,oldRoot);var changes=watch.takeRecords();watch.disconnect();if(xml.documentElement!==newRoot||newRoot.parentNode!==xml||oldRoot.parentNode!==null||donor.childNodes.length||changes.length!==1||changes[0].target!==xml||changes[0].addedNodes[0]!==newRoot||changes[0].removedNodes[0]!==oldRoot)throw 'actual App document root replacement';var prepared=xml.createElementNS('http://www.w3.org/1999/xhtml','h:span');prepared.textContent=xml.documentElement.textContent;if(prepared.ownerDocument!==xml||prepared.tagName!=='h:span'||prepared.namespaceURI!=='http://www.w3.org/1999/xhtml'||xml.documentElement.namespaceURI!=='urn:original'||xml.documentElement.prefix!=='p'||xml.contentType!=='application/xml')throw 'actual XML native records';copied=document.importNode(prepared,true);root.appendChild(copied);});};document.title='Document children ready';
</script></body></html>"#).unwrap();
    let mut app=App::new();app.resize(480,320);app.set_javascript_enabled(true);app.open(&file.0);
    assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    assert_eq!(app.document.title,"Document children ready","{}",app.scripting.as_ref().unwrap().report());
    let id=|app:&App,name:&str|(0..app.document.nodes.len()).find(|&node|app.document.attr(node,"id")==Some(name)).unwrap();
    let field=id(&app,"field");let run=id(&app,"run");let go=id(&app,"go");
    let click=|app:&mut App,node|{let rect=app.page.controls.iter().find(|rect|rect.node==node).unwrap();let (x,y)=(rect.x+10,app.content_top()+rect.y+10-app.scroll);app.pointer_down(x,y,false);app.pointer_up(x,y);};
    click(&mut app,field);app.paste("edited");
    let value=&app.forms.controls[&field].value;let editing=(value.text(),value.cursor,value.anchor,value.offset);
    click(&mut app,run);
    assert_eq!(app.document.title,"Document children active","{}",app.scripting.as_ref().unwrap().report());
    let bound=id(&app,"bound");let rect=app.page.border_rects[bound].unwrap();
    let label=app.page.runs.iter().filter(|run|run.x>=rect.x&&run.x<rect.x+rect.width&&run.y>=rect.y&&run.y<rect.y+rect.height).map(|run|run.text.as_str()).collect::<Vec<_>>().join(" ");
    assert_eq!(label.split_whitespace().collect::<Vec<_>>().join(" "),"Native document root active","complete imported label in its real box");
    let canvas=app.draw();assert_eq!(canvas.pixels[(app.content_top()+140-app.scroll) as usize*canvas.width+200]&0xffffff,0x123456);
    let value=&app.forms.controls[&field].value;assert_eq!((value.text(),value.cursor,value.anchor,value.offset),editing);
    assert_eq!(app.page.link_node_at(280,20),Some(go));
    let y=app.content_top()+20-app.scroll;let (_,hit)=app.primary_anchor_down(280,y,false);
    let (_,default)=app.release_anchor_pointer(hit,280,y,false,crate::scripting::AnchorMouseInput::default());
    let Some(crate::app::anchor::AnchorDefault::Link(target,_))=default else {panic!("real link")};
    app.open_link_target(target);assert_eq!(app.location.fragment.as_deref(), Some("end"));
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}

