//! Document order without a kept list, and the cost of lookups after changes.
use super::*;
use crate::dom_string::DomStringRef;
fn page(count:usize)->(Document,Forms,Page) {
    let mut markup=String::from("<html><body><div>");
    for index in 0..count {markup.push_str(&format!("<p id='key{index:05}'></p>"));}
    markup.push_str("</div></body></html>");
    let mut doc=crate::html::parse_loaded_document(&markup,&||Ok(())).unwrap();doc.scripting_enabled=true;
    let mut forms=Forms::new(&doc);let mut page=Page::new();assert_eq!(page.start(&mut doc,&mut forms,&[]).errors,0);
    (doc,forms,page)
}

#[test]
fn appended_leaves_keep_order_and_ids_right() {
    let (mut doc, mut forms, mut page) = page(12);
    let result = page.console_eval(&mut doc, &mut forms, r#"
var early=document.getElementById('key00000'),later=document.getElementById('key00001');var added=document.createElement('span');early.appendChild(added);
if(early.firstChild!==added||added.parentNode!==early||added.nextSibling!==null||!added.isConnected)throw 'appended topology';
if(added.compareDocumentPosition(later)!==4||document.getElementById('key00001')!==later)throw 'live order';
added.id='key00001';if(document.getElementById('key00001')!==added)throw 'duplicate order after ID mutation';
early.removeChild(added);if(document.getElementById('key00001')!==later||added.isConnected)throw 'removal';
"#);
    assert_eq!(result.errors, 0, "{}", page.report());
}

#[test]
fn a_lookup_after_a_change_does_not_visit_the_whole_document() {
    let changes=["var e=document.createElement('p');e.appendChild(document.createElement('i'));root.appendChild(e)",
        "root.insertBefore(document.createElement('i'),root.firstChild)","root.lastChild.remove()","root.appendChild(root.firstChild)","root.lastChild.id='z'"];
    let mut costs=Vec::new();
    for count in [100,6000] {
        let(mut doc,mut forms,mut page)=page(count);
        assert_eq!(page.console_eval(&mut doc,&mut forms,"var root=document.querySelector('div');").errors,0);
        costs.push(changes.map(|change|{
            assert_eq!(page.console_eval(&mut doc,&mut forms,change).errors,0,"{change}: {}",page.report());
            page.begin_job();
            let mut bridge=Bridge{doc:&mut doc,forms:&mut forms,state:&mut page.state};let before=(bridge.state.host_work,bridge.state.copy_work,bridge.state.retained);
            assert!(bridge.state.document_id(bridge.doc,DomStringRef::Scalar("key00050")).unwrap().is_some());
            for name in ["body","head","documentElement"] {bridge.get(DOCUMENT,name).unwrap();}
            assert_eq!((bridge.state.copy_work,bridge.state.retained),(before.1,before.2),"{change}");
            before.0-bridge.state.host_work
        }));
    }
    assert!(costs[1].iter().zip(&costs[0]).all(|(large,small)|*large<=small+10),"{costs:?}");
}

#[test]
fn moving_a_small_tree_costs_the_same_in_a_large_document() {
    let mut costs=Vec::new();
    for count in [100,6000] {
        let(mut doc,mut forms,mut page)=page(count);
        assert_eq!(page.console_eval(&mut doc,&mut forms,"var item=document.createElement('p'),box=document.createElement('div');item.appendChild(document.createElement('i')).appendChild(document.createElement('input'));").errors,0,"{}",page.report());
        page.begin_job();let before=page.state.host_work;
        page.runtime.execute("box.appendChild(item);document.body.appendChild(box);box.remove();box.removeChild(item);",&mut Bridge{doc:&mut doc,forms:&mut forms,state:&mut page.state}).unwrap();
        costs.push(before-page.state.host_work);
    }
    println!("{costs:?}");
    assert!(costs[1]<=costs[0]+10,"{costs:?}");
}

#[test]
fn walks_in_document_order_leave_out_what_hosts_keep_apart() {
    let mut doc=crate::html::parse_loaded_document("<html><body><p>a<b>c</b></p><template><i>d</i><template>e</template></template><noscript><u>f</u></noscript><div><iframe>g</iframe></div><s></s></body></html>",&||Ok(())).unwrap();
    doc.scripting_enabled=true;
    let walked:Vec<_>=std::iter::successors(Some(0),|&node|doc.next_active(node)).skip(1).map(|node|doc.nodes[node].kind.character_data().map_or_else(||tag(&doc,node).to_owned(),|text|format!("#{text}"))).collect();
    assert_eq!(walked,["html","head","body","p","#a","b","#c","template","noscript","div","iframe","s"]);
    for node in 0..doc.nodes.len() {assert_eq!(doc.active(node),std::iter::successors(Some(0),|&node|doc.next_active(node)).any(|other|other==node),"{node}");}
}

#[test]
fn root_body_and_head_are_the_first_children_of_their_kind() {
    use crate::html::Namespace;
    let mut doc=crate::html::parse_loaded_document("<html><head></head><body></body></html>",&||Ok(())).unwrap();
    let find=|doc:&Document,name:&str|(0..doc.nodes.len()).find(|&node|tag(doc,node)==name).unwrap();
    let(html,head,body)=(find(&doc,"html"),find(&doc,"head"),find(&doc,"body"));
    assert_eq!((doc.root_element(),doc.head(),doc.body()),(Some(html),Some(head),Some(body)));
    let mut add=|doc:&mut Document,name:&str,namespace,parent,before|{
        let node=doc.nodes.add(NodeKind::Element{tag:name.into(),id:None,href:None,attrs:Vec::new(),expanded_name:Vec::new()},namespace);
        doc.nodes.place_before(node,parent,before);node
    };
    // Deeper elements and other namespaces do not count.
    let division=add(&mut doc,"div",Namespace::Html,html,Some(head));
    for name in ["head","body"] {add(&mut doc,name,Namespace::Html,division,None);add(&mut doc,name,Namespace::Svg,html,Some(division));}
    assert_eq!((doc.head(),doc.body()),(Some(head),Some(body)));
    let frames=add(&mut doc,"frameset",Namespace::Html,html,Some(body));
    assert_eq!(doc.body(),Some(frames));
    doc.nodes.take_out(head);doc.nodes.take_out(frames);doc.nodes.take_out(body);
    assert_eq!((doc.head(),doc.body()),(None,None));
    doc.nodes.take_out(html);
    assert_eq!((doc.root_element(),doc.body()),(None,None));
    let body=add(&mut doc,"body",Namespace::Html,0,None);
    assert_eq!((doc.root_element(),doc.body()),(Some(body),Some(body)));
}
