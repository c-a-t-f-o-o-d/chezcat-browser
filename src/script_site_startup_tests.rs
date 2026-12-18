//! Original offline startup and native picture-element identity regressions.
use super::*;

fn fixture() -> (Document, Forms, Page) {
    let mut doc = crate::html::parse("<html><body><picture id=picture title=before><img id=image alt=fallback></picture><input id=neighbor value=seed></body></html>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::new();
    let location = crate::navigation::address("https://picture-startup.test/source", &crate::navigation::Location::home()).unwrap();
    page.set_location(&location);
    page.set_resource_base(&location);
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
    (doc, forms, page)
}

fn run(doc: &mut Document, forms: &mut Forms, page: &mut Page, source: &str) {
    page.runtime.execute(source, &mut Bridge { doc, forms, state: &mut page.state }).unwrap();
}

#[test]
fn picture_startup_reaches_next_statement_with_real_native_interface() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d, &mut f, &mut p, r#"
        var C=HTMLPictureElement,P=C.prototype,x=document.createElement('picture'),parsed=document.getElementById('picture');
        if(typeof C!=='function'||C.name!=='HTMLPictureElement'||C.length!==0||P.constructor!==C||Object.getPrototypeOf(C)!==HTMLElement||Object.getPrototypeOf(P)!==HTMLElement.prototype)throw 'picture interface hierarchy';
        for(var node of [x,parsed])if(!(node instanceof C)||Object.getPrototypeOf(node)!==P||node.constructor!==C||!(node instanceof HTMLElement)||!(node instanceof Element)||!(node instanceof Node)||Object.prototype.toString.call(node)!=='[object HTMLPictureElement]')throw 'native picture identity';
        document.title='picture startup reached';
    "#);
    assert_eq!(d.title, "picture startup reached");
}

#[test]
fn picture_startup_binding_descriptors_and_illegal_direct_construction() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d, &mut f, &mut p, r#"
        var C=HTMLPictureElement,g=Object.getOwnPropertyDescriptor(window,'HTMLPictureElement'),a=Object.getOwnPropertyDescriptor(C.prototype,'constructor');
        for(var desc of [g,a])if(!desc.writable||!desc.configurable||desc.enumerable||desc.value!==C)throw 'ordinary picture binding descriptor';
        for(var invoke of [function(){C();},function(){new C();},function(){Reflect.construct(C,[]);}]){var caught=false;try{invoke();}catch(e){caught=e instanceof TypeError;}if(!caught)throw 'direct HTML constructor must reject';}
        if(document.getElementById('picture').firstChild!==document.getElementById('image'))throw 'constructor refusal changed document';
    "#);
}

#[test]
fn picture_startup_inert_namespaces_clones_imports_and_connection() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d, &mut f, &mut p, r#"
        var doc=new Document(),ns='http://www.w3.org/1999/xhtml',x=doc.createElementNS(ns,'p:picture');
        x.setAttribute('title','original');x.appendChild(doc.createElementNS(ns,'img'));
        var clone=x.cloneNode(true),copy=document.importNode(x,true),attr=copy.getAttributeNode('title'),child=copy.firstChild,list=copy.childNodes;
        for(var node of [x,clone,copy])if(!(node instanceof HTMLPictureElement)||Object.getPrototypeOf(node)!==HTMLPictureElement.prototype||node.firstChild.localName!=='img')throw 'inert picture copies';
        if(clone===x||copy===x||clone.firstChild===x.firstChild||copy.firstChild===x.firstChild||clone.ownerDocument!==doc||copy.ownerDocument!==document||copy.getAttributeNode('title')===x.getAttributeNode('title'))throw 'independent picture clone/import';
        document.body.appendChild(copy);
        if(copy.firstChild!==child||copy.childNodes!==list||copy.getAttributeNode('title')!==attr||copy.parentNode!==document.body||child.parentNode!==copy)throw 'actual picture connection';
        for(var wrong of [doc.createElementNS('urn:foreign','picture'),doc.createElementNS(ns,'PICTURE'),document.createElement('div')])if(wrong instanceof HTMLPictureElement)throw 'exact HTML picture namespace and local name';
    "#);
}

#[test]
fn picture_startup_mutation_observer_and_neighbor_state_remain_native() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d, &mut f, &mut p, r#"
        var x=document.getElementById('picture'),image=x.firstChild,attr=x.getAttributeNode('title'),list=x.childNodes,watch=new MutationObserver(function(){});
        watch.observe(x,{attributes:true,attributeOldValue:true,childList:true});
        x.title='changed\ud800';var records=watch.takeRecords();
        if(records.length!==1||records[0].target!==x||records[0].attributeName!=='title'||records[0].oldValue!=='before'||attr.value!==x.title||x.getAttributeNode('title')!==attr||x.firstChild!==image||x.childNodes!==list)throw 'picture actual attribute mutation';
        x.removeChild(image);records=watch.takeRecords();
        if(records.length!==1||records[0].removedNodes[0]!==image||image.parentNode!==null||list.length!==0||document.getElementById('neighbor').value!=='seed')throw 'picture actual child mutation';
        watch.disconnect();
    "#);
}

#[test]
fn picture_startup_saved_binding_and_forged_prototype_grant_no_node_authority() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d, &mut f, &mut p, r#"
        var C=HTMLPictureElement,P=C.prototype,x=document.getElementById('picture'),id=Object.getOwnPropertyDescriptor(Element.prototype,'id'),calls=0;
        delete window.HTMLPictureElement;window.HTMLPictureElement=function Fake(){};
        if(!(x instanceof C)||Object.getPrototypeOf(x)!==P||x.constructor!==C||x instanceof window.HTMLPictureElement||!(document.createElement('picture') instanceof C))throw 'saved canonical picture identity';
        for(var bad of [{},Object.create(P)]){var caught=false;try{id.set.call(bad,{toString:function(){calls++;return 'forged';}});}catch(e){caught=e instanceof TypeError;}if(!caught||calls)throw 'picture prototype grants no native authority';}
        if(x.id!=='picture')throw 'forged receiver changed native picture';
    "#);
}

#[test]
fn picture_startup_child_realm_identity_and_captured_origin_guard_recover() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d, &mut f, &mut p, r#"
        var x=document.getElementById('picture'),frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);
        var child=frame.contentWindow,C=child.HTMLPictureElement,get=Object.getOwnPropertyDescriptor(child.Element.prototype,'id').get;
        if(C===HTMLPictureElement||C.prototype===HTMLPictureElement.prototype||Object.getPrototypeOf(C)!==child.HTMLElement||get.call(x)!=='picture')throw 'picture realm binding';
    "#);
    p.set_location(&crate::navigation::address("https://other-picture-startup.test/", &crate::navigation::Location::home()).unwrap());
    let before = format!("{:?}", d.nodes);
    let commits = p.state.dom_commits;
    p.begin_job();
    let error = p.runtime.execute("get.call(x);", &mut Bridge { doc: &mut d, forms: &mut f, state: &mut p.state }).unwrap_err();
    assert!(error.contains("origin") || error.contains("Security"), "{error}");
    assert_eq!(format!("{:?}", d.nodes), before);
    assert_eq!(p.state.dom_commits, commits);
    p.set_location(&crate::navigation::address("https://picture-startup.test/source", &crate::navigation::Location::home()).unwrap());
    p.begin_job();
    run(&mut d, &mut f, &mut p, "if(get.call(x)!=='picture'||!(x instanceof HTMLPictureElement))throw 'picture origin recovery';");
}
