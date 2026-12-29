//! Original connected live-range cases over real DOM transactions.
use super::*;
fn fixture() -> (Document, Forms, Page) {
    let mut doc=crate::html::parse_loaded_document("<html><body><div id='root'><b id='a'>A😀B</b><i id='b'>CD</i><em id='c'>EF</em></div><p id='neighbor'>keep</p></body></html>",&||Ok(())).unwrap();
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::new();
    let location = crate::navigation::address(
        "https://range.test/start",
        &crate::navigation::Location::home(),
    )
    .unwrap();
    page.set_location(&location);
    page.set_resource_base(&location);
    assert_eq!(
        page.start(&mut doc, &mut forms, &[]).errors,
        0,
        "{}",
        page.report()
    );
    run(&mut doc,&mut forms,&mut page,"var root=document.getElementById('root'),a=document.getElementById('a'),b=document.getElementById('b'),c=document.getElementById('c');");
    (doc, forms, page)
}
fn run(doc: &mut Document, forms: &mut Forms, page: &mut Page, source: &str) {
    let result = page.console_eval(doc, forms, source);
    assert_eq!(result.errors, 0, "{source}\n{}", page.report());
}
#[test]
fn dom_range_canonical_constructors_native_boundaries_utf16_and_clones() {
    let (mut doc, mut forms, mut page) = fixture();
    run(
        &mut doc,
        &mut forms,
        &mut page,
        r#"
var r=new Range(),s=document.createRange();
if(r===s||!(r instanceof Range)||!(r instanceof NodeRange)||!(r instanceof AbstractRange)||Object.getPrototypeOf(r)!==Range.prototype||Object.getPrototypeOf(Range)!==NodeRange||Object.getPrototypeOf(NodeRange)!==AbstractRange||r.constructor!==Range||Object.prototype.toString.call(r)!=='[object Range]')throw 'canonical range identity';
if(r.startContainer!==document||r.endContainer!==document||r.startOffset||r.endOffset||!r.collapsed||r.commonAncestorContainer!==document)throw 'initial document boundary';
var get=Object.getOwnPropertyDescriptor(NodeRange.prototype,'startContainer').get;
for(var fake of [{},document,a]){var caught=false;try{get.call(fake);}catch(e){caught=e instanceof TypeError;}if(!caught)throw 'getter brand';}
for(var C of [AbstractRange,NodeRange]){var caught=false;try{new C();}catch(e){caught=e instanceof TypeError;}if(!caught)throw 'illegal constructor';}
r.selectNodeContents(a);if(r.startContainer!==a||r.endOffset!==1||r.collapsed)throw 'child boundary';
r.setStart(a.firstChild,1);r.setEnd(a.firstChild,3);if(r.startOffset!==1||r.endOffset!==3||r.commonAncestorContainer!==a.firstChild)throw 'UTF16 offsets';
if(r.toString()!=='😀')throw 'UTF16 range string';r.setEnd(a.firstChild,2);if(r.toString()!=='\uD83D')throw 'exact unpaired UTF16 slice';r.setEnd(a.firstChild,3);
s=r.cloneRange();r.collapse();if(!r.collapsed||r.startOffset!==3||s.collapsed||s.startOffset!==1)throw 'independent clone and collapse';
r.setStartAfter(c);r.setEndBefore(a);if(!r.collapsed||r.startContainer!==root||r.startOffset!==0)throw 'crossed boundaries collapse';
r.selectNode(b);if(r.startContainer!==root||r.startOffset!==1||r.endOffset!==2)throw 'node selection';
var saved=Range;delete window.Range;if(!(r instanceof saved)||new saved().startContainer!==document)throw 'canonical saved constructor';
"#,
    );
}
#[test]
fn dom_range_live_insert_remove_move_replace_and_fragment_splice() {
    let (mut doc, mut forms, mut page) = fixture();
    run(
        &mut doc,
        &mut forms,
        &mut page,
        r#"
var r=new Range(),inside=new Range();r.setStart(root,1);r.setEnd(root,3);inside.selectNodeContents(b.firstChild);
var text=document.createTextNode('new');root.insertBefore(text,b);
if(r.startOffset!==1||r.endOffset!==4)throw 'strict insertion offset';
root.removeChild(b);if(inside.startContainer!==root||inside.startOffset!==2||!inside.collapsed||r.endOffset!==3)throw 'removed subtree retarget';
root.appendChild(a);if(r.startOffset!==0||r.endOffset!==2)throw 'same parent move order';
var into=new Range();into.selectNodeContents(c.firstChild);var replacement=document.createElement('span');root.replaceChild(replacement,c);
if(into.startContainer!==root||into.startOffset!==1||!into.collapsed||r.endOffset!==1)throw 'replacement retarget';
var fragment=document.createDocumentFragment(),x=document.createTextNode('X'),y=document.createTextNode('Y');fragment.appendChild(x);fragment.appendChild(y);var donor=new Range();donor.selectNodeContents(x);
root.insertBefore(fragment,replacement);if(donor.startContainer!==fragment||donor.startOffset!==0||!donor.collapsed||r.endOffset!==1)throw 'fragment splice live boundaries';
"#,
    );
}
#[test]
fn dom_range_live_character_data_inner_html_text_content_and_normalize() {
    let (mut doc, mut forms, mut page) = fixture();
    run(
        &mut doc,
        &mut forms,
        &mut page,
        r#"
var r=new Range(),old=a.firstChild;r.setStart(old,1);r.setEnd(old,4);old.data='changed';if(r.startOffset||r.endOffset||r.startContainer!==old)throw 'character replacement';
r.selectNodeContents(b.firstChild);b.textContent='new';if(r.startContainer!==b||r.startOffset||!r.collapsed)throw 'textContent subtree retirement';
r.selectNodeContents(c.firstChild);root.innerHTML='<span>replacement</span>';if(r.startContainer!==root||r.startOffset||!r.collapsed)throw 'innerHTML subtree retirement';
var parent=document.createElement('div'),empty=document.createTextNode(''),first=document.createTextNode('😀'),second=document.createTextNode('AB'),tail=document.createTextNode('');parent.appendChild(empty);parent.appendChild(first);parent.appendChild(second);parent.appendChild(tail);document.body.appendChild(parent);
var merged=new Range(),between=new Range(),removed=new Range();merged.setStart(second,1);merged.setEnd(second,2);between.setStart(parent,2);between.collapse(true);removed.selectNodeContents(empty);
parent.normalize();if(parent.childNodes.length!==1||parent.firstChild!==first||first.data!=='😀AB'||merged.startContainer!==first||merged.startOffset!==3||merged.endOffset!==4||between.startContainer!==first||between.startOffset!==2||removed.startContainer!==parent||removed.startOffset!==0)throw 'normalization boundaries';
"#,
    );
}
#[test]
fn dom_range_failed_mutation_and_quota_preserve_boundaries_and_recover() {
    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc,&mut forms,&mut page,"var r=new Range();r.selectNodeContents(a.firstChild);var savedStart=r.startContainer,savedEnd=r.endOffset;");
    let limit = page.state.limits.host_work;
    page.state.limits.host_work = 0;
    let result = page.console_eval(&mut doc, &mut forms, "root.removeChild(a);");
    assert_eq!(result.errors, 1);
    page.state.limits.host_work = limit;
    run(&mut doc,&mut forms,&mut page,"if(a.parentNode!==root||r.startContainer!==savedStart||r.endOffset!==savedEnd)throw 'failed mutation changed range';");
    let retained = page.state.retained;
    let old_limit = page.state.retained_limit;
    page.state.retained_limit = retained;
    // Fill already paid spare slots, then require actual backing growth.
    while page.state.ranges.len() < page.state.ranges.capacity() {
        let record = page.state.ranges[0];
        page.state.ranges.push(record);
    }
    let count = page.state.ranges.len();
    let result = page.console_eval(&mut doc, &mut forms, "new Range();");
    assert_eq!(result.errors, 1, "{}", page.report());
    assert_eq!(page.state.ranges.len(), count);
    assert_eq!(page.state.retained, retained);
    page.state.retained_limit = old_limit;
    run(&mut doc,&mut forms,&mut page,"var after=new Range();root.removeChild(a);if(r.startContainer!==root||r.startOffset!==0||!r.collapsed)throw 'recovered mutation';");
}

#[test]
fn dom_range_conversion_order_dom_errors_and_real_receiver_refusals() {
    let (mut doc, mut forms, mut page) = fixture();
    run(
        &mut doc,
        &mut forms,
        &mut page,
        r#"
var r=new Range(),offsetCalls=0;
try{r.setStart({}, {valueOf:function(){offsetCalls++;return 0;}});throw 'missing bad Node';}catch(e){if(!(e instanceof TypeError))throw e;}
if(offsetCalls)throw 'node conversion must precede numeric conversion';
for(var fake of [navigator,location,r]){try{r.selectNodeContents(fake);throw 'missing wrong native brand';}catch(e){if(!(e instanceof TypeError))throw e;}}
var attr=document.createAttribute('title');r.setStart(attr,{valueOf:function(){offsetCalls++;return 0;}});
if(offsetCalls!==1||r.startContainer!==attr||r.endContainer!==attr||r.startOffset||r.endOffset||!r.collapsed)throw 'genuine Attr conversion order and zero-length native boundaries';
r.selectNodeContents(a.firstChild);
try{r.setEnd(a.firstChild,99);throw 'missing offset refusal';}catch(e){if(!(e instanceof DOMException)||e.name!=='IndexSizeError')throw e;}
if(r.endOffset!==4)throw 'offset error mutated range';
r.setStart(a.firstChild,{valueOf:function(){r.setEnd(a.firstChild,2);return 1;}});
if(r.startOffset!==1||r.endOffset!==2)throw 'reentrant conversion clobbered native state';
r.setStart(a.firstChild,4294967296);if(r.startOffset!==0)throw 'unsigned long conversion';
var descriptor=Object.getOwnPropertyDescriptor(AbstractRange.prototype,'startOffset');
Object.defineProperty(r,'startOffset',{value:37,configurable:true});if(r.startOffset!==37||descriptor.get.call(r)!==0)throw 'ordinary property versus native slot';delete r.startOffset;
var f=document.createElement('iframe');f.hidden=true;document.body.appendChild(f);var w=f.contentWindow,read=w.Function('value','return value.startOffset;');
if(read(r)!==0||w.Range===Range||r instanceof w.Range)throw 'real owner prototypes';
var childRange=new w.Range();if(!(childRange instanceof w.Range)||childRange instanceof Range||childRange.startContainer!==w.document||childRange.endContainer!==w.document||childRange.startOffset||childRange.endOffset||!childRange.collapsed)throw 'genuine child constructor boundaries and canonical realm';
"#,
    );
    let other = crate::navigation::address(
        "https://other-range.test/changed",
        &crate::navigation::Location::home(),
    )
    .unwrap();
    page.set_location(&other);
    let result = page.console_eval(&mut doc, &mut forms, "read(r);");
    assert_eq!(result.errors, 1, "{}", page.report());
    assert!(page.report().contains("origin"), "{}", page.report());
}

#[test]
fn dom_range_promoted_inert_fragment_updates_real_destination_offsets() {
    let (mut doc, mut forms, mut page) = fixture();
    run(
        &mut doc,
        &mut forms,
        &mut page,
        r#"
var r=new Range();r.setStart(root,1);r.setEnd(root,3);
var t=document.createElement('template');t.innerHTML='<span>promoted</span>';var fragment=document.importNode(t.content,true),child=fragment.firstChild;
root.insertBefore(fragment,b);if(r.startOffset!==1||r.endOffset!==4||child.parentNode!==root||fragment.childNodes.length!==0)throw 'promoted insertion offsets';
var selected=new Range();selected.selectNodeContents(child.firstChild);if(selected.toString()!=='promoted')throw 'actual promoted native text';
"#,
    );
}
#[test]
fn dom_range_update_work_refusal_and_backing_copy_refusal_are_atomic() {
    let (mut baseline_doc, mut baseline_forms, mut baseline) = fixture();
    baseline.begin_job();
    let root_node = baseline_doc
        .nodes
        .iter()
        .position(|node| matches!(&node.kind,NodeKind::Element{id:Some(id),..}if id=="root"))
        .unwrap();
    let a_node = baseline_doc
        .nodes
        .iter()
        .position(|node| matches!(&node.kind,NodeKind::Element{id:Some(id),..}if id=="a"))
        .unwrap();
    let before = baseline.state.host_work;
    Bridge {
        doc: &mut baseline_doc,
        forms: &mut baseline_forms,
        state: &mut baseline.state,
    }
    .call(
        node_handle(root_node),
        "removeChild",
        &[Value::Host(node_handle(a_node))],
    )
    .unwrap();
    let mutation_work = before - baseline.state.host_work;
    let (mut doc, mut forms, mut page) = fixture();
    run(
        &mut doc,
        &mut forms,
        &mut page,
        "var r=new Range();r.selectNodeContents(a.firstChild);",
    );
    page.begin_job();
    page.state.host_work = mutation_work;
    let ranges = page
        .state
        .ranges
        .iter()
        .map(|range| (range.start, range.end))
        .collect::<Vec<_>>();
    let error = Bridge {
        doc: &mut doc,
        forms: &mut forms,
        state: &mut page.state,
    }
    .call(
        node_handle(root_node),
        "removeChild",
        &[Value::Host(node_handle(a_node))],
    )
    .unwrap_err();
    assert!(error.contains("work limit"), "{error}");
    assert_eq!(
        page.state
            .ranges
            .iter()
            .map(|range| (range.start, range.end))
            .collect::<Vec<_>>(),
        ranges
    );
    assert!(doc.nodes[root_node].children.contains(&a_node));
    page.begin_job();
    while page.state.ranges.len() < page.state.ranges.capacity() {
        let record = page.state.ranges[0];
        page.state.ranges.push(record);
    }
    let before = (
        page.state.ranges.len(),
        page.state.ranges.capacity(),
        page.state.retained,
    );
    page.state.copy_work = 0;
    assert!(Bridge {
        doc: &mut doc,
        forms: &mut forms,
        state: &mut page.state
    }
    .create_range(WINDOW, DOCUMENT)
    .is_err());
    assert_eq!(
        (
            page.state.ranges.len(),
            page.state.ranges.capacity(),
            page.state.retained
        ),
        before
    );
    run(&mut doc,&mut forms,&mut page,"var recovered=new Range();root.removeChild(a);if(!r.collapsed||r.startContainer!==root||r.startOffset!==0)throw 'live update recovery';");
}
#[test]
fn dom_range_inherited_getters_stay_on_their_declaring_prototypes() {
    let (mut doc, mut forms, mut page) = fixture();
    run(
        &mut doc,
        &mut forms,
        &mut page,
        r#"
var owners=[[AbstractRange.prototype,['startOffset','endOffset','collapsed']],[NodeRange.prototype,['startContainer','endContainer']],[Range.prototype,['commonAncestorContainer']]];
for(var declared of owners){for(var key of declared[1]){for(var other of owners){var found=Object.getOwnPropertyDescriptor(other[0],key);if(other===declared){if(!found||typeof found.get!=='function')throw 'declaring prototype lacks its getter: '+key;}else if(found!==undefined||Object.hasOwn(other[0],key))throw 'getter left its declaring prototype: '+key;}}}
var r=new Range(),text=a.firstChild;r.setStart(text,1);r.setEnd(text,3);
var read=function(owner,key){return Object.getOwnPropertyDescriptor(owner.prototype,key).get.call(r);};
if(read(AbstractRange,'startOffset')!==1||read(AbstractRange,'endOffset')!==3||read(AbstractRange,'collapsed')!==false||read(NodeRange,'startContainer')!==text||read(NodeRange,'endContainer')!==text||read(Range,'commonAncestorContainer')!==text)throw 'owner getters read a derived range';
if(r.startOffset!==1||r.endOffset!==3||r.collapsed||r.startContainer!==text||r.endContainer!==text||r.commonAncestorContainer!==text)throw 'derived range inherits owner getters';
"#,
    );
}
#[test]
fn dom_range_construction_leaves_trees_untouched_and_reuses_the_global_document() {
    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc,&mut forms,&mut page,"var delivered=0,documentWatch=new MutationObserver(function(list){delivered+=list.length;}),bodyWatch=new MutationObserver(function(list){delivered+=list.length;});documentWatch.observe(document,{childList:true});bodyWatch.observe(document.body,{childList:true,characterData:true,subtree:true});var markup=root.innerHTML,topLevel=document.childNodes.length,bodyLevel=document.body.childNodes.length,element=document.documentElement;");
    let before = (
        doc.nodes.len(),
        page.state.dom_commits,
        page.state.ranges.len(),
    );
    run(
        &mut doc,
        &mut forms,
        &mut page,
        r#"
var made=[new Range(),new Range(),new Range()];
for(var range of made){if(range.startContainer!==document||range.endContainer!==document||range.commonAncestorContainer!==document||range.startOffset||range.endOffset||!range.collapsed)throw 'constructed range must use the existing global document';}
if(made[0]===made[1]||made[1]===made[2]||made[0]===made[2])throw 'constructed ranges are distinct';
if(documentWatch.takeRecords().length||bodyWatch.takeRecords().length||delivered)throw 'construction queued a tree mutation record';
if(root.innerHTML!==markup||document.childNodes.length!==topLevel||document.body.childNodes.length!==bodyLevel||document.documentElement!==element)throw 'construction changed the document tree';
"#,
    );
    assert_eq!(
        (
            doc.nodes.len(),
            page.state.dom_commits,
            page.state.ranges.len()
        ),
        (before.0, before.1, before.2 + 3)
    );
    run(&mut doc,&mut forms,&mut page,"if(delivered)throw 'construction delivered a tree mutation record';");
}
#[test]
fn dom_range_saved_getters_read_native_endpoints_under_ordinary_shadowing() {
    let (mut doc, mut forms, mut page) = fixture();
    run(
        &mut doc,
        &mut forms,
        &mut page,
        r#"
var r=new Range(),first=a.firstChild,last=b.firstChild;r.setStart(first,1);r.setEnd(last,2);
var endOffset=Object.getOwnPropertyDescriptor(AbstractRange.prototype,'endOffset').get,collapsed=Object.getOwnPropertyDescriptor(AbstractRange.prototype,'collapsed').get,startContainer=Object.getOwnPropertyDescriptor(NodeRange.prototype,'startContainer').get,endContainer=Object.getOwnPropertyDescriptor(NodeRange.prototype,'endContainer').get;
Object.defineProperty(r,'endOffset',{value:41,configurable:true});Object.defineProperty(r,'collapsed',{value:true,configurable:true});Object.defineProperty(r,'startContainer',{value:root,configurable:true});Object.defineProperty(r,'endContainer',{value:document,configurable:true});
if(r.endOffset!==41||r.collapsed!==true||r.startContainer!==root||r.endContainer!==document)throw 'ordinary properties shadow the inherited getters';
if(endOffset.call(r)!==2)throw 'saved endOffset getter must read the native end offset';
if(collapsed.call(r)!==false)throw 'saved collapsed getter must read the native boundaries';
if(startContainer.call(r)!==first)throw 'saved startContainer getter must read the native start node';
if(endContainer.call(r)!==last)throw 'saved endContainer getter must read the native end node';
var copied=r.cloneRange();if(copied.startContainer!==first||copied.startOffset!==1||copied.endContainer!==last||copied.endOffset!==2||copied.collapsed)throw 'shadowing must not change native boundary storage';
r.collapse(false);if(collapsed.call(r)!==true||startContainer.call(r)!==last||endOffset.call(r)!==2)throw 'saved getters follow later native changes';
"#,
    );
}
#[test]
fn dom_range_end_offset_collapsed_and_end_container_getters_refuse_wrong_receivers() {
    let (mut doc, mut forms, mut page) = fixture();
    run(
        &mut doc,
        &mut forms,
        &mut page,
        r#"
var getters=[['endOffset',Object.getOwnPropertyDescriptor(AbstractRange.prototype,'endOffset').get],['collapsed',Object.getOwnPropertyDescriptor(AbstractRange.prototype,'collapsed').get],['endContainer',Object.getOwnPropertyDescriptor(NodeRange.prototype,'endContainer').get]];
for(var entry of getters){for(var fake of [{},document,a,Range.prototype]){var caught=false;try{entry[1].call(fake);}catch(e){caught=e instanceof TypeError;}if(!caught)throw entry[0]+' getter accepted a wrong receiver';}}
var r=new Range();r.selectNodeContents(a.firstChild);if(getters[0][1].call(r)!==4||getters[1][1].call(r)!==false||getters[2][1].call(r)!==a.firstChild)throw 'getters still accept a genuine range';
"#,
    );
}
#[test]
fn dom_range_set_end_refuses_invalid_receivers_and_nodes_like_set_start() {
    let (mut doc, mut forms, mut page) = fixture();
    run(
        &mut doc,
        &mut forms,
        &mut page,
        r#"
var r=new Range(),text=a.firstChild,calls=0,probe={valueOf:function(){calls++;return 0;}},fixed=new StaticRange({startContainer:root,startOffset:0,endContainer:root,endOffset:0});r.selectNodeContents(text);
for(var key of ['setStart','setEnd']){
for(var bad of [{},null,undefined,'text',5,navigator,location,r]){var caught=false;try{r[key](bad,probe);}catch(e){caught=e instanceof TypeError;}if(!caught)throw key+' accepted an invalid Node';}
for(var fake of [{},document,a,navigator,fixed]){var caught=false;try{Range.prototype[key].call(fake,text,probe);}catch(e){caught=e instanceof TypeError;}if(!caught)throw key+' accepted an invalid receiver';}
if(calls)throw key+' converted the offset of a refused call';
}
if(r.startContainer!==text||r.startOffset!==0||r.endContainer!==text||r.endOffset!==4)throw 'refused boundary call changed the range';
"#,
    );
}
#[test]
fn dom_range_boundary_setters_require_both_arguments() {
    let (mut doc, mut forms, mut page) = fixture();
    run(
        &mut doc,
        &mut forms,
        &mut page,
        r#"
var r=new Range(),text=a.firstChild,refused=0;r.setStart(text,1);r.setEnd(text,3);
for(var attempt of [function(){r.setStart();},function(){r.setStart(text);},function(){r.setEnd();},function(){r.setEnd(text);}]){try{attempt();}catch(e){if(e instanceof TypeError)refused++;}}
if(refused!==4)throw 'missing required boundary argument must throw TypeError: '+refused;
if(r.startContainer!==text||r.startOffset!==1||r.endContainer!==text||r.endOffset!==3)throw 'refused boundary call changed the range';
"#,
    );
}
#[test]
fn dom_range_offset_conversion_completes_before_doctype_refusal() {
    let (mut doc, mut forms, mut page) = fixture();
    run(
        &mut doc,
        &mut forms,
        &mut page,
        r#"
var r=new Range(),text=a.firstChild,type=document.implementation.createHTMLDocument('typed').doctype,calls=0;r.setStart(text,1);r.setEnd(text,3);
for(var key of ['setStart','setEnd']){var seen='none',expected=calls+1;
try{r[key](type,{valueOf:function(){calls++;root.setAttribute('data-converted',key);return 0;}});}catch(e){seen=e instanceof DOMException?e.name:'other';}
if(seen!=='InvalidNodeTypeError')throw key+' on a doctype reported '+seen;
if(calls!==expected||root.getAttribute('data-converted')!==key)throw key+' checked the doctype before offset conversion completed';}
if(r.startContainer!==text||r.startOffset!==1||r.endContainer!==text||r.endOffset!==3)throw 'refused doctype boundary changed the range';
"#,
    );
}
#[test]
fn dom_range_non_finite_boundary_offsets_convert_to_zero() {
    let (mut doc, mut forms, mut page) = fixture();
    run(
        &mut doc,
        &mut forms,
        &mut page,
        r#"
var r=new Range(),text=a.firstChild;
for(var value of [NaN,Infinity,-Infinity]){
r.setStart(text,2);r.setEnd(text,3);r.setStart(text,value);
if(r.startContainer!==text||r.startOffset!==0||r.endContainer!==text||r.endOffset!==3)throw 'setStart must convert '+value+' to zero';
r.setStart(text,2);r.setEnd(text,3);r.setEnd(text,value);
if(r.endContainer!==text||r.endOffset!==0||r.startContainer!==text||r.startOffset!==0||!r.collapsed)throw 'setEnd must convert '+value+' to zero';
}
"#,
    );
}
#[test]
fn dom_range_fractional_boundary_offsets_truncate_then_wrap() {
    let (mut doc, mut forms, mut page) = fixture();
    run(
        &mut doc,
        &mut forms,
        &mut page,
        r#"
var r=new Range(),text=a.firstChild;r.selectNodeContents(text);
r.setStart(text,1.9);if(r.startOffset!==1||r.endOffset!==4)throw 'positive fraction truncates toward zero';
r.setEnd(text,3.999);if(r.endOffset!==3||r.startOffset!==1)throw 'positive end fraction truncates toward zero';
r.setStart(text,-0.9);if(r.startOffset!==0||r.endOffset!==3)throw 'fraction above minus one truncates to zero';
r.setStart(text,4294967297.5);if(r.startOffset!==1||r.endOffset!==3)throw 'fraction above the modulus truncates then wraps';
r.setEnd(text,8589934594.75);if(r.endOffset!==2||r.startOffset!==1)throw 'fraction above twice the modulus truncates then wraps';
r.setEnd(text,-4294967292.5);if(r.endOffset!==4||r.startOffset!==1)throw 'negative end fraction truncates toward zero then wraps';
r.setStart(text,-4294967293.25);if(r.startOffset!==3||r.endOffset!==4)throw 'negative start fraction truncates toward zero then wraps';
"#,
    );
}
#[test]
fn dom_range_negative_one_offset_wraps_and_fails_the_length_check() {
    let (mut doc, mut forms, mut page) = fixture();
    run(
        &mut doc,
        &mut forms,
        &mut page,
        r#"
var r=new Range(),text=a.firstChild;r.setStart(text,1);r.setEnd(text,3);
for(var key of ['setStart','setEnd']){for(var node of [text,root,a]){for(var offset of [-1,4294967295]){var seen='none';try{r[key](node,offset);}catch(e){seen=e instanceof DOMException?e.name:'other';}
if(seen!=='IndexSizeError')throw key+' with '+offset+' reported '+seen;
if(r.startContainer!==text||r.startOffset!==1||r.endContainer!==text||r.endOffset!==3)throw key+' with '+offset+' changed the range';}}}
r.setEnd(text,-4294967292);if(r.endOffset!==4||r.startOffset!==1)throw 'negative offsets wrap by the modulus instead of clamping';
r.setStart(text,-4294967294);if(r.startOffset!==2||r.endOffset!==4)throw 'negative start offsets wrap by the modulus instead of clamping';
"#,
    );
}
#[test]
fn dom_range_set_end_before_start_collapses_both_endpoints() {
    let (mut doc, mut forms, mut page) = fixture();
    run(
        &mut doc,
        &mut forms,
        &mut page,
        r#"
var r=new Range();r.setStart(root,2);r.setEnd(root,3);if(r.startOffset!==2||r.endOffset!==3||r.collapsed)throw 'ordered boundaries';
r.setEnd(root,1);if(r.startContainer!==root||r.startOffset!==1||r.endContainer!==root||r.endOffset!==1||!r.collapsed)throw 'setEnd before the start in one container collapses both endpoints';
r.setStart(b.firstChild,1);r.setEnd(c.firstChild,2);if(r.startContainer!==b.firstChild||r.endContainer!==c.firstChild||r.collapsed)throw 'ordered boundaries across siblings';
r.setEnd(a.firstChild,3);if(r.startContainer!==a.firstChild||r.startOffset!==3||r.endContainer!==a.firstChild||r.endOffset!==3||!r.collapsed)throw 'setEnd before the start in tree order collapses both endpoints';
r.setStart(a.firstChild,1);r.setEnd(c,1);r.setEnd(b,0);if(r.startContainer!==a.firstChild||r.startOffset!==1||r.endContainer!==b||r.endOffset!==0||r.collapsed)throw 'setEnd after the start changes only the end';
"#,
    );
}
#[test]
fn dom_range_set_start_before_and_set_end_after_use_current_sibling_indexes() {
    let (mut doc, mut forms, mut page) = fixture();
    run(
        &mut doc,
        &mut forms,
        &mut page,
        r#"
var r=new Range();r.setStartBefore(b);if(r.startContainer!==root||r.startOffset!==1)throw 'setStartBefore uses the parent and the node index';
r.setEndAfter(b);if(r.endContainer!==root||r.endOffset!==2||r.startContainer!==root||r.startOffset!==1||r.collapsed)throw 'setEndAfter uses the parent and the index after the node';
var lead=document.createElement('u');root.insertBefore(lead,a);
r.setStartBefore(a);if(r.startContainer!==root||r.startOffset!==1)throw 'setStartBefore uses the current sibling index';
r.setEndAfter(c);if(r.endContainer!==root||r.endOffset!==4||r.startContainer!==root||r.startOffset!==1)throw 'setEndAfter uses the current sibling index';
r.setStartBefore(a.firstChild);r.setEndAfter(a.firstChild);if(r.startContainer!==a||r.startOffset!==0||r.endContainer!==a||r.endOffset!==1||r.collapsed)throw 'relative boundaries around an attached Text child';
"#,
    );
}
