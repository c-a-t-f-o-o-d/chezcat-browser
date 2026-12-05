//! Legacy feature query through actual local App input, paint and hit testing.
use super::*;

struct Fixture(std::path::PathBuf);
impl Drop for Fixture {fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}

#[test]
fn dom_implementation_feature_actual_app_trusted_input_paint_and_stable_neighbors() {
    let fixture=Fixture(std::env::temp_dir().join(format!("chezcat-legacy-feature-{}.html",std::process::id())));
    std::fs::write(&fixture.0,r#"<!doctype html><html><head><title>Legacy query ready</title><style>
html,body{margin:0;background:white}#go{position:absolute;left:20px;top:20px;width:160px;height:32px}#neighbor{position:absolute;left:220px;top:20px;width:200px;height:32px}#out{position:absolute;left:20px;top:100px;width:300px;height:40px;margin:0;color:#123456;font-size:24px}#stable{position:absolute;left:20px;top:180px;width:100px;height:24px}
</style></head><body><button id=go>Query</button><input id=neighbor value=seed><p id=out>Waiting</p><a id=stable href=#destination>Go</a><div id=destination></div><script>
document.getElementById('go').onclick=function(e){
 if(!e.isTrusted)throw 'native input';
 var ancestryCaught;try{Object.prototype.isPrototypeOf.call(null,document);}catch(e){ancestryCaught=e;}if(!(ancestryCaught instanceof TypeError)||!Object.prototype.isPrototypeOf.call(Object.prototype,document))throw 'native ancestry receiver';
 var calls=0,poison={toString:function(){calls++;throw 'ignored';}},f=DOMImplementation.prototype.hasFeature,impl=document.implementation;
 if(f.call(impl,poison,Symbol())!==true||calls||f.length!==0||impl!==document.implementation)throw 'legacy native query';
 var caught;try{f.call(document,poison);}catch(error){caught=error;}if(!(caught instanceof TypeError)||calls)throw 'native brand';
 for(var name of ['createHTMLDocument','createDocumentType','createDocument']){if(Object.hasOwn(impl,name)||Object.getOwnPropertyDescriptor(impl,name)!==undefined)throw 'inherited factory method';}
 var source=String.raw({raw:['Legacy query delivered','']},'\ud800'.repeat(2)).padStart(Math.f16round(Math.sumPrecise([1e16,26,-1e16])),' \t').padEnd(Math.f16round(Math.sumPrecise([1e16,28,-1e16])),' \n').trimStart().trimEnd();if(unescape(escape(source))!==source||escape('\ud800')!=='%uD800')throw 'legacy caption roundtrip';var captionMarkup=source.bold();if(captionMarkup!=='<b>'+source+'</b>'||source.link('a"b')!=='<a href="a&quot;b">'+source+'</a>')throw 'legacy string markup';var decodedCaption=decodeURIComponent('Legacy%20query%20delivered'.concat({toString:function(){return '\ud800'.repeat(2);}}));if(decodedCaption!==source)throw 'decoded caption';source=decodedCaption.toUpperCase().split('|',{valueOf:function(){return 1;}})[0].toLowerCase();if(!source.startsWith('legacy query delivered'))throw 'uppercase caption';if(source.isWellFormed())throw 'unpaired input';var uriCaught;try{encodeURIComponent(source);}catch(e){uriCaught=e;}if(!(uriCaught instanceof URIError)||decodeURIComponent(encodeURIComponent(source.toWellFormed()))!==source.toWellFormed())throw 'caption URI boundary';if(!source.includes('\ud800')||!source.startsWith('legacy')||!source.endsWith('\ud800', {valueOf:function(){return source.length;}}))throw 'raw caption predicates';if(Error.prototype.toString.call({name:'',message:source})!==source)throw 'raw error formatting';var rawError=new Error(source,{cause:source});if(rawError.message!==source||rawError.cause!==source||rawError.toString()!=='Error: '+source)throw 'raw error message';var repaired=source.toWellFormed();if(!repaired.isWellFormed()||repaired!=='legacy query delivered\ufffd\ufffd')throw 'repaired caption';var captions=Map.groupBy([repaired],function(){return 'caption';});if(captions.getOrInsert('caption',[])!==captions.get('caption'))throw 'existing caption';var selected=captions.getOrInsertComputed('selected',function(){return captions.get('caption');});var memo=new WeakMap(),captionKey={};if(memo.getOrInsert(captionKey,selected)!==selected)throw 'memo caption';var captionResult=memo.getOrInsertComputed(captionKey,function(){throw 'existing memo';});var captionSet=new Set(captionResult).union(new Set(captionResult)).intersection(new Set(captionResult)).difference(new Set()).symmetricDifference(new Set());if(!captionSet.isSubsetOf(new Set(captionResult))||!captionSet.isSupersetOf(new Set(captionResult))||!captionSet.isDisjointFrom(new Set()))throw 'caption predicates';if(!Error.isError(new TypeError('caption'))||Error.isError({name:'TypeError'}))throw 'caption error brand';if(Object.prototype.toString.call(Error.prototype)!=='[object Object]'||Object.prototype.toString.call(new Error())!=='[object Error]')throw 'caption error tag';var captionCause={kept:1},captionError=new TypeError('caption',{cause:captionCause});if(captionError.cause!==captionCause||Object.getOwnPropertyDescriptor(captionError,'cause').enumerable)throw 'caption error cause';var captionAggregate=new AggregateError([captionError],'caption',new Proxy({cause:captionCause},{has:function(t,k){return k in t;}}));if(captionAggregate.cause!==captionCause||captionAggregate.errors[0]!==captionError)throw 'caption aggregate cause';function CaptionErrorTarget(){}var captionConstructed=Reflect.construct(AggregateError,[[captionError],'caption',{cause:captionCause}],CaptionErrorTarget);if(Object.getPrototypeOf(captionConstructed)!==CaptionErrorTarget.prototype||!Error.isError(captionConstructed)||captionConstructed.cause!==captionCause)throw 'caption aggregate construction';var captionProxy=new Proxy(captionError,new Error());if(captionProxy.cause!==captionCause||Error.isError(captionProxy)||Object.prototype.toString.call(captionProxy)!=='[object Object]')throw 'caption proxy error';var formatNode=document.createElement('div');Object.defineProperty(formatNode,Symbol.toStringTag,{value:'Caption\ud800',configurable:true});if(Object.prototype.toString.call(formatNode)!=='[object Caption\ud800]')throw 'native checked raw tag';delete formatNode[Symbol.toStringTag];formatNode.name='Caption';formatNode.message='ready';if(Error.prototype.toString.call(formatNode)!=='Caption: ready')throw 'native error formatting';var revocableCaption=Proxy.revocable({text:repaired},{});if(revocableCaption.proxy.text!==repaired)throw 'revocable caption';revocableCaption.revoke();var revokedCaption=false;try{revocableCaption.proxy.text;}catch(e){revokedCaption=e instanceof TypeError;}if(!revokedCaption||revocableCaption.revoke()!==undefined)throw 'revoked caption';var grouped=Object.groupBy(captionSet,function(){return 'caption';});if(Object.getPrototypeOf(grouped)!==null)throw 'caption groups';if(!new RegExp('^'+RegExp.escape(grouped.caption[0])+'$','u').test(grouped.caption[0]))throw 'escaped caption';var made=impl.createHTMLDocument(grouped.caption[0]);if(Object.hasOwn(made.implementation,'createHTMLDocument'))throw 'inert inherited factory';
 for(var owner of [impl,made.implementation]){
  if(Object.keys(owner).length||Object.getOwnPropertyNames(owner).length||Reflect.ownKeys(owner).length)throw 'native own key snapshot';
  var keys=[];for(var key in owner)keys.push(key);
  for(var name of ['hasFeature','createHTMLDocument','createDocumentType','createDocument']){if(keys.indexOf(name)<0)throw 'inherited factory enumeration';}
 }
 if(!Reflect.set(impl,'authorTitle',made.title))throw 'implementation reflected author state';impl.createHTMLDocument=function(){return 'author';};if(impl.createHTMLDocument()!=='author'||DOMImplementation.prototype.createHTMLDocument.call(impl,'native').title!=='native')throw 'actual own shadow';delete impl.createHTMLDocument;if(Object.keys(impl).join(',')!=='authorTitle'||impl.createHTMLDocument('restored').title!=='restored'||Object.hasOwn(made.implementation,'authorTitle'))throw 'actual own restoration';
 var captionWidth=Number.parseFloat('300\ud800');if(Math.hypot({valueOf:function(){return 180;}},{valueOf:function(){return 240;}})!==captionWidth||Math.max(-0,captionWidth)!==300||Math.min(Infinity,captionWidth)!==300)throw 'checked math geometry';if(captionWidth!==300)throw 'raw numeric layout';document.getElementById('out').style.width=captionWidth+'px';
 var captionHeight=Number.parseInt('28\ud800',{valueOf:function(){return 16;}});if(captionHeight!==40)throw 'raw radix layout';document.getElementById('out').style.height=captionHeight+'px';
 document.getElementById('out').textContent=Reflect.get(impl,'authorTitle',{});document.title=Reflect.get(impl,'authorTitle',null);
};
</script></body></html>"#).unwrap();
    let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&fixture.0);
    assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
    let node=|app:&App,id:&str|(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(id)).unwrap();
    let neighbor=node(&app,"neighbor");app.forms.script_set_value(neighbor,"edited neighbor").unwrap();
    {let e=&mut app.forms.controls.get_mut(&neighbor).unwrap().value;e.cursor=5;e.anchor=2;e.offset=1;}
    let original=(app.raw.clone(),app.location.clone(),app.script_epoch);
    let before=app.draw().pixels;
    let rect=app.page.controls.iter().find(|r|r.node==node(&app,"go")).unwrap();
    let(x,y)=(rect.x+rect.width/2,app.content_top()+rect.y+rect.height/2-app.scroll);
    app.pointer_down(x,y,false);app.pointer_up(x,y);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    assert_eq!(app.document.title,"legacy query delivered��");
    let rect=app.page.border_rects[node(&app,"out")].unwrap();assert_eq!((rect.x,rect.y,rect.width,rect.height),(20,100,300,40));
    let after=app.draw();assert_ne!(before,after.pixels);
    let top=(app.content_top()+100-app.scroll)as usize;
    assert!((top..top+40).any(|y|after.pixels[y*after.width+20..y*after.width+320].contains(&0x123456)));
    let e=&app.forms.controls[&neighbor].value;assert_eq!((e.text(),e.cursor,e.anchor,e.offset),("edited neighbor".into(),5,2,1));
    assert_eq!(app.page.link_node_at(70,192),Some(node(&app,"stable")));assert_eq!(app.page.link_at(70,192),Some("#destination"));
    assert_eq!((app.raw.clone(),app.location.clone(),app.script_epoch),original);
}
