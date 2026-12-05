//! Exact native collection named lookup through native App input and paint.
use super::*;
use std::sync::atomic::{AtomicUsize,Ordering};

const MARKUP:&str=r#"<!doctype html><html><head><title>Code units ready</title>
<style>html,body{margin:0;background:white}#go{position:absolute;left:20px;top:20px;width:160px;height:32px}#neighbor{position:absolute;left:220px;top:20px;width:200px;height:32px}#out{position:absolute;left:20px;top:100px;width:300px;height:40px;margin:0;color:#123456;font-size:24px}#stable{position:absolute;left:20px;top:180px;width:100px;height:24px}#out.ready{color:#654321}</style>
</head><body><button id=go>Search key</button><input id=neighbor value=seed><p id=out>Waiting</p><a id=stable href=#destination>Go</a><div id=destination></div><script>
var round=0;
document.getElementById('go').onclick=function(e){
if(!e.isTrusted)throw 'native input';
var d=document.implementation.createHTMLDocument('owner'),p=d.createElement('p'),q=d.createElement('p'),raw='A\ud800z';d.body.appendChild(p);d.body.appendChild(q);p.setAttribute('id',raw);q.setAttribute('name','A�z');var list=d.body.children,calls=0;
if(Reflect.defineProperty(list,'0',{value:q})!==false||Reflect.defineProperty(list,raw,{value:q})!==false)throw 'reflected native definition refusal';var definedSelection=Symbol('defined selection');if(!Reflect.defineProperty(list,definedSelection,{value:round===0?p:q}))throw 'reflected selected node definition';
Object.defineProperties(list,{roundMarker:{value:round,writable:true,configurable:true}});if(list.roundMarker!==round)throw 'bulk ordinary value';var actual=HTMLCollection.prototype.namedItem.call(list,{toString:function(){calls++;return round===0?raw:'A�z';}});var scalarDescriptor=Object.getOwnPropertyDescriptor(list,'A�z');if(!scalarDescriptor||scalarDescriptor.value!==q||scalarDescriptor.writable||scalarDescriptor.enumerable||!scalarDescriptor.configurable||!Object.hasOwn(list,'A�z'))throw 'scalar native own descriptor';var nativeDescriptor=Object.getOwnPropertyDescriptor(list,raw);if(!nativeDescriptor||nativeDescriptor.value!==p||nativeDescriptor.writable!==false||nativeDescriptor.enumerable!==false||nativeDescriptor.configurable!==true||!Object.hasOwn(list,raw))throw 'native raw own descriptor';if(calls!==1||actual!==(round===0?p:q)||list[raw]!==p||!(raw in list)||(delete list[raw])!==false||Reflect.get(list,raw,{})!==p||d.getElementsByTagName('p')[raw]!==p)throw 'exact live named node';
var canonical=Object.getOwnPropertyDescriptor(HTMLCollection.prototype,'namedItem');delete HTMLCollection.prototype.namedItem;q.id='namedItem';if(!('namedItem' in list)||(delete list.namedItem)!==false||list.namedItem!==q)throw 'canonical scalar presence/delete';Object.defineProperty(HTMLCollection.prototype,'namedItem',canonical);
var indexRefused=false;try{Object.defineProperty(list,'0',{value:q});}catch(error){indexRefused=error instanceof TypeError;}if(!indexRefused)throw 'indexed definition refusal';if(Reflect.set(list,'0',q)!==false||Reflect.set(list,'9',q)!==false)throw 'indexed Set refusal';var selected=Reflect.get(list,String(round===0?0:1),{});if(selected!==actual)throw 'reflected native index';var names=Object.getOwnPropertyNames(list);if(names.join('|')!==['0','1',raw,'A�z','roundMarker'].join('|')||Object.keys(list).join('|')!=='0|1')throw 'own name snapshot';selected=list[names[round===0?2:3]];if(selected!==actual)throw 'named snapshot paint';selected=Reflect.get(list,definedSelection,{});if(selected!==actual)throw 'defined node paint';var out=document.getElementById('out');out.className=selected===q?'ready':'';
var P=Object.getPrototypeOf(list),paintCalls=0,paintReceiver={roundMarker:list.roundMarker};Object.defineProperty(P,'paintMarker',{get:function(){paintCalls++;if(this!==paintReceiver)throw 'scalar getter receiver';return this.roundMarker;},configurable:true});var paint=Reflect.get(list,'paintMarker',paintReceiver);delete P.paintMarker;if(paintCalls!==1||paint!==round)throw 'scalar prototype dispatch';var paintSymbol=Symbol('paint');Object.defineProperty(list,paintSymbol,{get:function(){if(this!==paintReceiver)throw 'Symbol getter receiver';return this.roundMarker;},configurable:true});var symbolPaint=Reflect.get(list,paintSymbol,paintReceiver);if(symbolPaint!==paint)throw 'Symbol paint value';out.textContent='Key '+symbolPaint;document.title='Code units key '+round;round++;
};
</script></body></html>"#;

struct Fixture(std::path::PathBuf);
impl Fixture {
    fn new()->Self {
        static NEXT:AtomicUsize=AtomicUsize::new(0);
        let path=std::env::temp_dir().join(format!("chezcat-app-collection-named-exact-tests-{}-{}.html",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        std::fs::write(&path,MARKUP).unwrap();Self(path)
    }
}
impl Drop for Fixture {fn drop(&mut self){let _=std::fs::remove_file(&self.0);}}
fn node(app:&App,name:&str)->usize {(0..app.document.nodes.len()).find(|&n|app.document.attr(n,"id")==Some(name)).unwrap()}

#[test]
fn collection_named_exact_actual_app_public_inert_lookup_drives_paint_and_retains_interaction() {
    let fixture=Fixture::new();let mut app=App::new();app.resize(640,480);app.set_javascript_enabled(true);app.open(&fixture.0);
    assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0);
    let neighbor=node(&app,"neighbor");app.forms.script_set_value(neighbor,"edited neighbor").unwrap();
    {let editor=&mut app.forms.controls.get_mut(&neighbor).unwrap().value;editor.cursor=5;editor.anchor=2;editor.offset=1;}
    let raw=app.raw.clone();let location=app.location.clone();let epoch=app.script_epoch;
    let go=node(&app,"go");let rect=app.page.controls.iter().find(|rect|rect.node==go).unwrap();
    let (x,y)=(rect.x+rect.width/2,app.content_top()+rect.y+rect.height/2-app.scroll);
    let mut before=app.draw().pixels;
    for index in [0,1] {
        app.pointer_down(x,y,false);app.pointer_up(x,y);
        assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
        assert_eq!(app.document.title,format!("Code units key {index}"));
        let output=node(&app,"out");let rect=app.page.border_rects[output].unwrap();
        assert_eq!((rect.x,rect.y,rect.width,rect.height),(20,100,300,40));
        let text:String=app.page.runs.iter().filter(|run|run.x>=20&&run.x<320&&run.y>=100&&run.y<140).map(|run|run.text.as_str()).collect();
        assert_eq!(text,format!("Key{index}"));
        let after=app.draw();assert_ne!(before,after.pixels);
        let top=(app.content_top()+100-app.scroll) as usize;
        assert!((top..top+40).any(|y|after.pixels[y*after.width+20..y*after.width+320].contains(&(if index==0{0x123456}else{0x654321}))));
        before=after.pixels;
        let editor=&app.forms.controls[&neighbor].value;
        assert_eq!((editor.text(),editor.cursor,editor.anchor,editor.offset),("edited neighbor".into(),5,2,1));
        assert_eq!(app.page.link_node_at(70,192),Some(node(&app,"stable")));
        assert_eq!(app.page.link_at(70,192),Some("#destination"));
        assert_eq!(app.raw,raw);assert_eq!(app.location,location);assert_eq!(app.script_epoch,epoch);
    }
}
