//! Actual App XML record binding through imported HTML data.
use super::*;
#[test]
fn pi_domstring_actual_app_typed_validation_real_pi_text_binding_pixels_editor_and_link(){
    struct Fixture(PathBuf);
    impl Drop for Fixture {fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
    let file=Fixture(std::env::temp_dir().join(format!("chezcat-pi-domstring-{}.html",std::process::id())));
    std::fs::write(&file.0,r#"<?App-Marker ready?><!doctype html><html><head><?xml-stylesheet href=ignored-instruction.css?><style>body{margin:0;background:white}#field{position:absolute;left:10px;top:10px;width:140px;height:30px}#run{position:absolute;left:10px;top:65px;width:140px;height:30px}#bound{position:absolute;left:10px;top:120px;display:block;width:220px;height:30px;background:#eeeeee}#go{position:absolute;left:260px;top:10px;display:block;width:100px;height:30px;background:#2040e0}</style></head><body><input id=field value=seed><button id=run type=button>Update units</button><span id=bound>seed</span><a id=go href=#end>Continue</a><div id=end></div><script>
var marker=document.firstChild;if(marker.nodeType!==7||!(marker instanceof ProcessingInstruction)||marker.target!=='App-Marker'||marker.data!=='ready'||marker.ownerDocument!==document||document.head.firstChild.nodeType!==8||document.head.firstChild.data.indexOf('xml-stylesheet')<0)throw 'native parsed instruction and inert reserved target';
var root=document.getElementById('bound'),xml=null,owner=null,source=null,copied=null;root.textContent='';var observer=new MutationObserver(function(records){if(records.length!==1||records[0].target!==root||records[0].addedNodes[0]!==copied||owner.contentType!=='application/xml'||owner.defaultView!==null||owner.createAttribute('MiXeD').name!=='MiXeD'||source.ownerDocument!==owner||source.firstChild.nodeType!==7||source.firstChild.target!=='display'||copied.ownerDocument!==document||copied.firstChild.nodeType!==7||copied.firstChild.target!=='display'||copied.firstChild.data!=='Native PI active'||copied.lastChild.nodeType!==3||copied.firstChild.ownerDocument!==document||copied.getAttributeNodeNS(null,'MiXeD').value!=='case'||source.getAttributeNode('MiXeD').ownerDocument!==owner)throw 'actual Native PI kind and imported CData';root.style.backgroundColor='#123456';document.title='Native PI active';});observer.observe(root,{childList:true});document.getElementById('run').onclick=function(event){if(!event.isTrusted)throw 'native trusted callback';Promise.resolve().then(function(){owner=new Document();if(owner instanceof XMLDocument||Object.getPrototypeOf(owner)!==Document.prototype)throw 'actual generic Document interface';source=owner.createElementNS('http://www.w3.org/1999/xhtml','span');source.setAttributeNode(owner.createAttribute('MiXeD'));source.getAttributeNode('MiXeD').value='case';var caught=false;try{owner.createProcessingInstruction('\ud800','held');}catch(e){caught=Object.getPrototypeOf(e)===DOMException.prototype&&e instanceof DOMException&&e.name==='InvalidCharacterError'&&e.code===5;}if(!caught)throw 'actual typed PI target refusal';caught=false;try{owner.implementation.createDocumentType('invalid>','','');}catch(e){caught=Object.getPrototypeOf(e)===DOMException.prototype&&e.code===5&&e.name==='InvalidCharacterError';}if(!caught)throw 'actual typed doctype refusal';var bracePi=owner.createProcessingInstruction('\u{10400}','\u{1F431}');if(bracePi.target!=='\uD801\uDC00'||bracePi.data!=='\ud83d\udc31')throw 'native PI received code points';caught=false;try{owner.createProcessingInstruction('\u{F0000}','x');}catch(e){caught=e instanceof DOMException&&e.code===5;}if(!caught)throw 'out of XML name range';var formatted='\ud800<\udfff'.replace(/[<>]/g,function(token){return token==='<'?'&lt;':'&gt;';});if(formatted!=='\ud800&lt;\udfff')throw 'exact formatter output';var part=owner.createProcessingInstruction('display','Native PI active');source.appendChild(part);source.appendChild(owner.createTextNode(part.data));if(source.tagName!=='span'||source.getAttribute('mixed')!==null)throw 'real XML kind before import';copied=document.importNode(source,true);root.appendChild(copied);});};document.title='Native PI ready';
</script><div id=table-owner><table>BeforeRow<tr><?Row-Marker ready?><td>InsideCell</table></div><script>
var host=document.getElementById('table-owner'),table=host.lastChild,row=table.firstChild.firstChild;
if(host.firstChild.nodeType!==3||host.firstChild.data!=='BeforeRow'||table.localName!=='table'||table.firstChild.localName!=='tbody'||row.localName!=='tr'||row.parentNode!==table.firstChild||row.firstChild.target!=='Row-Marker'||row.firstChild.data!=='ready'||row.lastChild.localName!=='td'||row.lastChild.textContent!=='InsideCell')throw 'native table placement';
</script><section id=format-owner><p><a href=#end data-marker=one>First</p>Second</a></section><script>
var formatOwner=document.getElementById('format-owner'),firstLink=formatOwner.firstChild.firstChild,secondLink=formatOwner.lastChild;
if(firstLink===secondLink||secondLink.localName!=='a'||firstLink.textContent!=='First'||secondLink.textContent!=='Second'||secondLink.parentNode!==formatOwner||secondLink.getAttribute('href')!=='#end'||secondLink.getAttribute('data-marker')!=='one')throw 'native reconstructed anchor';
secondLink.setAttribute('data-marker','two');if(firstLink.getAttribute('data-marker')!=='one')throw 'aliased formatting attribute';
</script><style>#adopt-p a{position:absolute;left:260px;top:65px;display:block;width:100px;height:30px;background:#154783}</style><section id=adopt-owner><a href=#end>First<p id=adopt-p>Adopted</a>Outside</p></section><script>
var adoptedHost=document.getElementById('adopt-owner'),adoptedBlock=document.getElementById('adopt-p'),adoptedLink=adoptedBlock.firstChild;
if(adoptedHost.lastChild!==adoptedBlock||adoptedHost.firstChild===adoptedLink||adoptedHost.firstChild.textContent!=='First'||adoptedLink.textContent!=='Adopted'||adoptedBlock.lastChild.data!=='Outside'||adoptedLink.getAttribute('href')!=='#end')throw 'adopted native block edge';
</script></body></html>"#).unwrap();
    let mut app=App::new();app.resize(480,320);app.set_javascript_enabled(true);app.open(&file.0);
    assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    assert_eq!(app.document.title,"Native PI ready","{}",app.scripting.as_ref().unwrap().report());
    let id=|app:&App,name:&str|(0..app.document.nodes.len()).find(|&node|app.document.attr(node,"id")==Some(name)).unwrap();
    let field=id(&app,"field");let run=id(&app,"run");let go=id(&app,"go");
    let click=|app:&mut App,node|{let rect=app.page.controls.iter().find(|rect|rect.node==node).unwrap();let (x,y)=(rect.x+10,app.content_top()+rect.y+10-app.scroll);app.pointer_down(x,y,false);app.pointer_up(x,y);};
    click(&mut app,field);app.paste("edited");
    let value=&app.forms.controls[&field].value;let editing=(value.text(),value.cursor,value.anchor,value.offset);
    click(&mut app,run);
    assert_eq!(app.document.title,"Native PI active","{}",app.scripting.as_ref().unwrap().report());
    let bound=id(&app,"bound");let rect=app.page.border_rects[bound].unwrap();
    let label=app.page.runs.iter().filter(|run|run.x>=rect.x&&run.x<rect.x+rect.width&&run.y>=rect.y&&run.y<rect.y+rect.height).map(|run|run.text.as_str()).collect::<Vec<_>>().join(" ");
    assert_eq!(label.split_whitespace().collect::<Vec<_>>().join(" "),"Native PI active","complete imported label in its real box");
    let canvas=app.draw();assert_eq!(canvas.pixels[(app.content_top()+140-app.scroll) as usize*canvas.width+200]&0xffffff,0x123456);
    let value=&app.forms.controls[&field].value;assert_eq!((value.text(),value.cursor,value.anchor,value.offset),editing);
    assert_eq!(app.page.link_node_at(280,20),Some(go));
    let adopted=app.document.nodes[id(&app,"adopt-p")].children[0];
    assert_eq!(app.page.link_node_at(280,75),Some(adopted),"reparented link hit in its rendered box");
    let y=app.content_top()+20-app.scroll;let (_,hit)=app.primary_anchor_down(280,y,false);
    let (_,default)=app.release_anchor_pointer(hit,280,y,false,crate::scripting::AnchorMouseInput::default());
    let Some(crate::app::anchor::AnchorDefault::Link(target,_))=default else {panic!("real link")};
    app.open_link_target(target);assert_eq!(app.location.fragment.as_deref(), Some("end"));
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
}

