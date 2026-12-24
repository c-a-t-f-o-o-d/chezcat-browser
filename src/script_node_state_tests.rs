//! Original joint per-node backing acceptance.
use super::*;
fn page()->(Document,Forms,Page) {
    let mut doc=crate::html::parse_loaded_document("<html><body><p>kept</p></body></html>",&||Ok(())).unwrap();
    let mut nodes=Vec::new();nodes.try_reserve_exact(doc.nodes.len()+8).unwrap();nodes.append(&mut doc.nodes);doc.nodes=nodes.into();
    doc.scripting_enabled=true;let mut forms=Forms::new(&doc);let mut page=Page::new();
    assert_eq!(page.start(&mut doc,&mut forms,&[]).errors,0);(doc,forms,page)
}
fn capacities(doc:&Document)->(usize,usize,usize) {(doc.nodes.id_links().unwrap().capacity(),doc.nodes.parents().capacity(),doc.nodes.positions().capacity())}
#[test]
fn node_state_joint_exact_metadata_refuses_before_publishing_any_vector_and_reuses_paid_spares() {
    let(mut doc,mut forms,mut page)=page();let nodes=doc.nodes.len();let core=doc.nodes.capacity();
    let before=page.state.retained;let old=capacities(&doc);assert_eq!(old,(nodes,nodes,nodes));
    assert_eq!(before,document_bytes(&doc)+page.state.node_sets_storage_bytes());
    let bytes=size_of::<[u32;2]>()+size_of::<Option<usize>>()+size_of::<usize>();page.state.retained_limit=before+bytes-1;
    let mut bridge=Bridge{doc:&mut doc,forms:&mut forms,state:&mut page.state};
    assert!(bridge.create_dom_node(NodeKind::DocumentFragment).is_err());
    assert_eq!(capacities(bridge.doc),old);assert_eq!(bridge.doc.nodes.len(),nodes);assert_eq!(bridge.doc.nodes.capacity(),core);
    bridge.state.retained_limit+=1;bridge.state.copy_work=0;
    assert!(bridge.create_dom_node(NodeKind::DocumentFragment).is_err());assert_eq!(capacities(bridge.doc),old);
    bridge.state.copy_work=(nodes+1)*bytes+size_of::<Node>();
    bridge.create_dom_node(NodeKind::DocumentFragment).unwrap();
    assert_eq!(bridge.state.copy_work,0);assert_eq!(bridge.state.retained,before+bytes);
    assert_eq!(capacities(bridge.doc),(nodes+1,nodes+1,nodes+1));
    assert_eq!(bridge.doc.nodes.capacity(),core);
}
