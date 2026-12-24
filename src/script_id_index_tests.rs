//! Lookups by id: the first element in document order, after every way to
//! write an id, and without any storage per lookup or per id.
use super::*;
use crate::dom_string::DomStringRef::{Raw, Scalar};
fn page(markup:&str)->(Document,Forms,Page) {
    let mut doc=crate::html::parse_loaded_document(markup,&||Ok(())).unwrap();doc.scripting_enabled=true;
    let mut forms=Forms::new(&doc);let mut page=Page::new();
    assert_eq!(page.start(&mut doc,&mut forms,&[]).errors,0);
    (doc,forms,page)
}
fn element(doc:&Document,name:&str)->usize {doc.nodes.iter().position(|node|matches!(&node.kind,NodeKind::Element{tag,..}if tag==name)).unwrap()}

#[test]
fn id_index_pays_for_each_node_once_and_lookups_are_charged() {
    let(mut doc,mut forms,mut page)=page("<html><head></head><body><p></p><i></i><i></i><i></i></body></html>");
    let node=element(&doc,"p");
    assert_eq!(doc.nodes.id_links().unwrap().len(),doc.nodes.len());
    assert_eq!(page.state.retained,document_bytes(&doc)+page.state.node_sets_storage_bytes());
    let mut bridge=Bridge{doc:&mut doc,forms:&mut forms,state:&mut page.state};
    let facts=bridge.doc.nodes.fact_bytes();
    bridge.set(node_handle(node),"id",Value::String("new".into())).unwrap();
    assert_eq!(bridge.doc.nodes.fact_bytes(),facts);
    let before=bridge.state.retained;
    assert_eq!(bridge.state.document_id(bridge.doc,Scalar("new")).unwrap(),Some(node));
    assert_eq!(bridge.state.document_id(bridge.doc,Scalar("ne")).unwrap(),None);
    assert_eq!(bridge.state.document_id(bridge.doc,Scalar("")).unwrap(),None);
    assert_eq!(bridge.state.retained,before);
    bridge.state.host_work=0;assert!(bridge.state.document_id(bridge.doc,Scalar("new")).is_err());
}

#[test]
fn id_index_duplicate_first_document_order_tracks_moves_renames_and_detach() {
    let(mut doc,mut forms,mut page)=page("<html><body><div id='same'></div><p id='same'></p></body></html>");
    let(div,p)=(element(&doc,"div"),element(&doc,"p"));
    assert_eq!(page.state.document_id(&doc,Scalar("same")).unwrap(),Some(div));
    let outcome=page.console_eval(&mut doc,&mut forms,"var d=document.getElementById('same');document.body.appendChild(d);document.title=document.getElementById('same').tagName;");
    assert_eq!(outcome.errors,0);assert_eq!(doc.title,"P");
    assert_eq!(page.state.document_id(&doc,Scalar("same")).unwrap(),Some(p));
    let outcome=page.console_eval(&mut doc,&mut forms,"document.getElementById('same').id='other';document.title=document.getElementById('same').tagName;document.body.removeChild(d);document.title=String(document.getElementById('same'));");
    assert_eq!(outcome.errors,0);assert_eq!(doc.title,"null");
    assert_eq!(page.state.document_id(&doc,Scalar("other")).unwrap(),Some(p));
}

#[test]
fn id_index_finds_each_of_many_owners_and_wide_ids() {
    let mut markup=String::from("<html><body>");
    for index in (0..6_000).rev(){markup.push_str(&format!("<p id='key{index:05}'></p>"));}
    let wide_id="x".repeat(32_000);
    markup.push_str(&format!("<p id='{wide_id}'></p></body></html>"));
    let(doc,_,mut page)=page(&markup);
    for index in 0..6_000 {
        let id=format!("key{index:05}");let node=page.state.document_id(&doc,Scalar(&id)).unwrap().unwrap();
        assert_eq!(doc.attr(node,"id"),Some(id.as_str()));
    }
    assert!(page.state.document_id(&doc,Scalar(&wide_id)).unwrap().is_some());
}

#[test]
fn id_index_follows_every_way_to_write_an_id() {
    let(mut doc,mut forms,mut page)=page("<html><body><p id=a></p><div></div><template><i id=kept></i></template></body></html>");
    let result=page.console_eval(&mut doc,&mut forms,r#"
var p=document.getElementById('a'),div=document.querySelector('div');function at(id){return document.getElementById(id)}
p.id='b';if(at('a')!==null||at('b')!==p)throw 'property';
p.setAttribute('id','c');if(at('b')!==null||at('c')!==p)throw 'setAttribute';
p.setAttribute('ID','d');if(at('c')!==null||at('d')!==p)throw 'setAttribute in upper case';
p.setAttributeNS(null,'id','e');if(at('d')!==null||at('e')!==p)throw 'setAttributeNS';
p.setAttributeNS('urn:x','x:id','other');if(at('other')!==null||at('e')!==p)throw 'an attribute of another namespace';
var attr=p.getAttributeNode('id');attr.value='f';if(at('e')!==null||at('f')!==p)throw 'attribute node value';
p.removeAttributeNode(attr);if(at('f')!==null)throw 'removeAttributeNode';
p.setAttributeNode(attr);if(at('f')!==p)throw 'setAttributeNode';
p.removeAttribute('id');if(at('f')!==null)throw 'removeAttribute';
if(p.toggleAttribute('id')!==true||at('')!==null)throw 'empty id';
p.id='g';var copy=p.cloneNode(true);if(at('g')!==p)throw 'a clone outside the document';
document.body.insertBefore(copy,p);if(at('g')!==copy)throw 'a clone in front';
copy.remove();if(at('g')!==p)throw 'removed again';
div.innerHTML='<b id=h>x</b><b id=h>y</b>';if(at('h')!==div.firstChild)throw 'innerHTML';
div.firstChild.remove();if(at('h')!==div.firstChild)throw 'the second of two';
div.textContent='';if(at('h')!==null)throw 'textContent';
if(at('kept')!==null)throw 'template content';
p.id='\ud800';if(at('\ud800')!==p||at('\ufffd')!==null)throw 'an unpaired surrogate';
"#);
    assert_eq!(result.errors,0,"{}",page.report());
    let p=element(&doc,"p");
    assert_eq!(page.state.document_id(&doc,Raw(&[0xd800])).unwrap(),Some(p));
}
