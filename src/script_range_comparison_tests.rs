//! Native range query ordering and source-preserving comparison witnesses.
use super::*;
fn fixture()->(Document,Forms,Page){
 let mut d=crate::html::parse_loaded_document("<!doctype html><html><body><div id=root><b id=a>A😀B</b><span id=b>Next</span></div></body></html>",&||Ok(())).unwrap();
 d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::new();
 assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);
 run(&mut d,&mut f,&mut p,"var root=document.getElementById('root'),a=document.getElementById('a'),b=document.getElementById('b'),text=a.firstChild,r=document.createRange();r.setStart(text,1);r.setEnd(text,3);");(d,f,p)
}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,s:&str){p.begin_job();p.runtime.execute(s,&mut Bridge{doc:d,forms:f,state:&mut p.state}).unwrap();}
#[test]
fn range_comparison_native_node_guards_and_same_origin_method_realms(){
 let(mut d,mut f,mut p)=fixture();
 p.set_location(&crate::navigation::address("https://range-query.test/start",&crate::navigation::Location::home()).unwrap());
 run(&mut d,&mut f,&mut p,r#"
var attr=document.createAttribute('title'),inert=new Document(),node=inert.createElement('div'),seen=0,caught=0;
try{r.comparePoint(attr,{valueOf:function(){seen++;return 0;}});}catch(e){if(e instanceof DOMException&&e.name==='WrongDocumentError')caught++;}
if(r.isPointInRange(node,0)||r.intersectsNode(node))throw 'genuine inert nodes have independent native roots';
if(caught!==1||seen!==1||r.startOffset!==1||r.endOffset!==3)throw 'genuine native node root guards';
var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var child=frame.contentWindow;
var read=child.Function('range','node','return range.comparePoint(node,2)===0&&range.intersectsNode(node);');
if(!read(r,text))throw 'same origin caller';
try{child.Range.prototype.comparePoint.call(r,text,999);}catch(e){if(e instanceof child.DOMException&&!(e instanceof DOMException)&&e.name==='IndexSizeError')caught++;}
if(caught!==2)throw 'called method exception realm';
"#);
 p.set_location(&crate::navigation::address("https://range-query-other.test/changed",&crate::navigation::Location::home()).unwrap());
 let result=p.console_eval(&mut d,&mut f,"read(r,text);");
 assert_eq!(result.errors,1,"{}",p.report());assert!(p.report().contains("origin"),"{}",p.report());
 run(&mut d,&mut f,&mut p,"if(r.comparePoint(text,2)!==0||r.startOffset!==1||r.endOffset!==3)throw 'main caller recovery';");
}
#[test]
fn range_comparison_modes_points_exact_units_and_live_boundaries(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var s=document.createRange();s.setStart(text,0);s.setEnd(text,2);
if(r.compareBoundaryPoints(0,s)!==1||r.compareBoundaryPoints(1,s)!==1||r.compareBoundaryPoints(2,s)!==1||r.compareBoundaryPoints(3,s)!==-1)throw 'four mode endpoint pairs';
if(r.compareBoundaryPoints(65536,s)!==1||r.compareBoundaryPoints(-65533,s)!==-1)throw 'unsigned short mode';
if(r.comparePoint(text,0)!==-1||r.comparePoint(text,1)!==0||r.comparePoint(text,2)!==0||r.comparePoint(text,3)!==0||r.comparePoint(text,4)!==1)throw 'exact unit point ordering';
if(!r.isPointInRange(text,1)||!r.isPointInRange(text,2)||!r.isPointInRange(text,3)||r.isPointInRange(text,0)||r.isPointInRange(text,4))throw 'inclusive point boundaries';
if(r.startContainer!==text||r.startOffset!==1||r.endOffset!==3||text.nodeValue!=='A😀B')throw 'queries mutated source';
text.insertData(0,'X');if(r.startOffset!==2||r.endOffset!==4||r.comparePoint(text,1)!==-1||!r.isPointInRange(text,3))throw 'current live points';
"#);
}
#[test]
fn range_comparison_intersections_roots_and_strict_node_edges(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var detached=document.createElement('div');detached.appendChild(document.createTextNode('Other'));
if(!r.intersectsNode(a)||!r.intersectsNode(root)||!r.intersectsNode(document)||r.intersectsNode(b)||r.intersectsNode(detached)||r.isPointInRange(detached,999))throw 'roots and ancestor intersections';
r.selectNode(a);if(!r.intersectsNode(a)||r.intersectsNode(b))throw 'touching sibling edges';
r.setStart(root,1);r.collapse(true);if(r.intersectsNode(a)||r.intersectsNode(b)||!r.intersectsNode(root))throw 'collapsed strict edges';
r.selectNodeContents(detached);if(!r.intersectsNode(detached)||r.intersectsNode(root)||!r.isPointInRange(detached,0))throw 'same detached root';
"#);
}
#[test]
fn range_comparison_typed_errors_root_precedence_and_required_arguments(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var other=document.createElement('div'),s=document.createRange();s.selectNodeContents(other);var count=0;
function check(name,call){try{call();}catch(e){if(e.name===name){count++;return;}}throw name;}
check('WrongDocumentError',function(){r.compareBoundaryPoints(0,s);});
check('NotSupportedError',function(){r.compareBoundaryPoints(4,s);});
check('WrongDocumentError',function(){r.comparePoint(other,999);});
check('IndexSizeError',function(){r.comparePoint(text,5);});
check('IndexSizeError',function(){r.isPointInRange(text,-1);});
check('InvalidNodeTypeError',function(){r.comparePoint(document.doctype,0);});
check('InvalidNodeTypeError',function(){r.isPointInRange(document.doctype,0);});
check('TypeError',function(){r.compareBoundaryPoints(0,{});});
check('TypeError',function(){r.comparePoint(text);});
check('TypeError',function(){r.isPointInRange();});
check('TypeError',function(){r.intersectsNode();});
if(count!==11||r.startContainer!==text||r.startOffset!==1||r.endOffset!==3)throw 'error count or mutation';
"#);
}
#[test]
fn range_comparison_conversion_order_reentry_and_canonical_data_methods(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var seen=0,source=r.cloneRange(),offset={valueOf:function(){seen++;r.setStart(text,0);return 0;}};
if(r.comparePoint(text,offset)!==0||seen!==1||r.startOffset!==0)throw 'conversion reentry must precede snapshot';
var mode={valueOf:function(){seen++;return 4;}},caught=0;
try{r.compareBoundaryPoints(mode,{});}catch(e){if(e instanceof TypeError)caught++;}
if(seen!==2||caught!==1)throw 'source brand after mode conversion before algorithm';
try{Range.prototype.comparePoint.call({},text,{valueOf:function(){seen++;return 0;}});}catch(e){if(e instanceof TypeError)caught++;}
try{r.comparePoint({},{valueOf:function(){seen++;return 0;}});}catch(e){if(e instanceof TypeError)caught++;}
if(seen!==2||caught!==3)throw 'receiver and node brand before offset conversion';
var sentinel={};try{r.comparePoint(text,{valueOf:function(){throw sentinel;}});}catch(e){if(e===sentinel)caught++;}
var desc=Object.getOwnPropertyDescriptor(Range.prototype,'comparePoint'),saved=desc.value;
if(desc.get!==undefined||!desc.writable||!desc.configurable||!desc.enumerable||saved.name!=='comparePoint'||saved.length!==2||saved!==r.comparePoint||caught!==4)throw 'ordinary canonical data method';
delete Range.prototype.comparePoint;if(r.comparePoint!==undefined||saved.call(r,text,1)!==0)throw 'captured method after deletion';
"#);
}

#[test]
fn range_comparison_work_deadline_storage_and_fresh_recovery(){
 for profile in 0..4 {
  let(mut d,mut f,mut p)=fixture();p.begin_job();
  let Value::Host(receiver)=p.runtime.execute("r",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap() else {panic!("Range")};
  let record=p.state.ranges[0];
  let before=(p.state.retained,p.state.inert_documents.backing_bytes(),d.nodes.len(),p.state.dom_commits,p.state.ranges.len());
  let limit=p.state.retained_limit;
  match profile {0=>p.state.host_work=0,1=>p.state.host_work=3,2=>{p.state.host_work=4096;p.state.execution_deadline=Some(Instant::now());},_=>{p.state.retained_limit=p.state.retained;p.state.copy_work=0;}}
  let args=[Value::Host(record.start.node),Value::Number(2.0)];
  let mut bridge=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};
  let result=bridge.validate_range_call(receiver,crate::javascript::range_interface::COMPARE_POINT,&args).map_err(|_|"preflight".to_string()).and_then(|()|bridge.range_call(receiver,crate::javascript::range_interface::COMPARE_POINT,&args));
  if profile==3 {assert!(matches!(result,Ok(Value::Number(0.0))));}else{assert!(result.is_err());}
  assert_eq!((p.state.retained,p.state.inert_documents.backing_bytes(),d.nodes.len(),p.state.dom_commits,p.state.ranges.len()),before);
  assert_eq!((p.state.ranges[0].start,p.state.ranges[0].end),(record.start,record.end));
  p.state.retained_limit=limit;
  run(&mut d,&mut f,&mut p,"if(r.comparePoint(text,2)!==0||!r.isPointInRange(text,2)||text.nodeValue!=='A😀B')throw 'query fresh recovery';");
 }
}
#[test]
fn range_collapse_treats_object_arguments_as_true_without_converting_them(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var seen=0,flag={valueOf:function(){seen++;return 0;},toString:function(){seen++;return '';}};
r.collapse(flag);if(seen!==0)throw 'collapse converted its object argument';
if(!r.collapsed||r.startContainer!==text||r.startOffset!==1||r.endContainer!==text||r.endOffset!==1)throw 'an object argument collapses to the start';
r.setEnd(text,3);r.collapse({});if(!r.collapsed||r.startOffset!==1||r.endOffset!==1)throw 'an empty object collapses to the start';
r.setEnd(text,3);r.collapse([]);if(!r.collapsed||r.startOffset!==1||r.endOffset!==1)throw 'an empty array collapses to the start';
r.setEnd(text,3);r.collapse(false);if(!r.collapsed||r.startOffset!==3||r.endOffset!==3)throw 'false still collapses to the end';
if(seen!==0)throw 'conversion hooks ran during collapse';
"#);
}
#[test]
fn range_common_ancestor_of_an_ancestor_and_descendant_pair_is_the_ancestor(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var next=b.firstChild;
r.setStart(root,0);r.setEnd(text,2);if(r.startContainer!==root||r.endContainer!==text||r.commonAncestorContainer!==root)throw 'ancestor start with descendant end';
r.setStart(text,1);r.setEnd(root,2);if(r.startContainer!==text||r.endContainer!==root||r.commonAncestorContainer!==root)throw 'descendant start with ancestor end';
r.setStart(a,0);r.setEnd(text,4);if(r.startContainer!==a||r.endContainer!==text||r.commonAncestorContainer!==a)throw 'direct parent start with child end';
r.setStart(document,0);r.setEnd(next,1);if(r.startContainer!==document||r.endContainer!==next||r.commonAncestorContainer!==document)throw 'document start with deep descendant end';
r.setStart(next,1);r.setEnd(document.body,1);if(r.startContainer!==next||r.endContainer!==document.body||r.commonAncestorContainer!==document.body)throw 'deep descendant start with body end';
"#);
}
#[test]
fn range_common_ancestor_does_not_depend_on_boundary_offsets(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var count=0;
for(var i=0;i<=1;i++){for(var j=0;j<=1;j++){r.setStart(a,i);r.setEnd(b,j);if(r.startContainer!==a||r.startOffset!==i||r.endContainer!==b||r.endOffset!==j||r.commonAncestorContainer!==root)throw 'sibling element offsets changed the ancestor';count++;}}
for(var i=0;i<=4;i++){for(var j=i;j<=4;j++){r.setStart(text,i);r.setEnd(text,j);if(r.startContainer!==text||r.startOffset!==i||r.endContainer!==text||r.endOffset!==j||r.commonAncestorContainer!==text)throw 'text offsets changed the ancestor';count++;}}
for(var j=0;j<=4;j++){r.setStart(root,0);r.setEnd(text,j);if(r.startContainer!==root||r.endContainer!==text||r.endOffset!==j||r.commonAncestorContainer!==root)throw 'descendant offsets changed the ancestor';count++;}
for(var i=0;i<=2;i++){for(var j=i;j<=2;j++){r.setStart(root,i);r.setEnd(root,j);if(r.startContainer!==root||r.startOffset!==i||r.endContainer!==root||r.endOffset!==j||r.commonAncestorContainer!==root)throw 'element offsets changed the ancestor';count++;}}
if(count!==30)throw 'offset combinations';
"#);
}
#[test]
fn range_common_ancestor_follows_the_tree_after_split_merge_removal_and_move(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var next=b.firstChild,s=document.createRange();s.setStart(next,1);s.setEnd(next,3);
if(s.commonAncestorContainer!==next)throw 'single text container';
var tail=next.splitText(2);
if(s.startContainer!==next||s.startOffset!==1||s.endContainer!==tail||s.endOffset!==1||s.commonAncestorContainer!==b)throw 'split text siblings share their parent';
b.normalize();
if(s.endContainer!==next||s.endOffset!==3||s.commonAncestorContainer!==next)throw 'merged text is the container again';
r.setEnd(next,2);if(r.startContainer!==text||r.endContainer!==next||r.commonAncestorContainer!==root)throw 'separate branches share the root element';
root.removeChild(b);
if(r.endContainer!==root||r.endOffset!==1||r.commonAncestorContainer!==root||!s.collapsed||s.startContainer!==root||s.commonAncestorContainer!==root)throw 'removed branch boundaries move to the old parent';
a.appendChild(b);r.setEnd(next,2);
if(b.parentNode!==a||r.startContainer!==text||r.endContainer!==next||r.commonAncestorContainer!==a)throw 'moved branch shares its new parent';
"#);
}
#[test]
fn range_comparison_start_to_end_orders_this_end_against_the_source_start(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var s=document.createRange(),next=b.firstChild,how=Range.START_TO_END;
function place(range,from,to){range.setStart(text,0);range.setEnd(text,to);range.setStart(text,from);}
if(how!==1||Range.prototype.START_TO_END!==1)throw 'constant value';
place(r,0,2);place(s,2,4);if(r.compareBoundaryPoints(how,s)!==0)throw 'this end equal to the source start';
place(r,0,3);place(s,1,4);if(r.compareBoundaryPoints(how,s)!==1)throw 'this end after the source start';
place(r,0,1);place(s,2,4);if(r.compareBoundaryPoints(how,s)!==-1)throw 'this end before the source start';
r.setStart(text,1);r.setEnd(root,1);s.setEnd(next,2);s.setStart(root,1);
if(r.compareBoundaryPoints(how,s)!==0)throw 'this end equal to the source start across containers';
if(r.startContainer!==text||r.startOffset!==1||r.endContainer!==root||r.endOffset!==1||s.startContainer!==root||s.startOffset!==1||s.endContainer!==next||s.endOffset!==2)throw 'comparison moved a boundary';
"#);
}
#[test]
fn range_comparison_end_to_end_orders_this_end_against_the_source_end(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var s=document.createRange(),next=b.firstChild,how=Range.END_TO_END;
function place(range,from,to){range.setStart(text,0);range.setEnd(text,to);range.setStart(text,from);}
if(how!==2||Range.prototype.END_TO_END!==2)throw 'constant value';
place(r,0,3);place(s,1,3);if(r.compareBoundaryPoints(how,s)!==0)throw 'this end equal to the source end';
place(r,0,4);place(s,1,2);if(r.compareBoundaryPoints(how,s)!==1)throw 'this end after the source end';
place(r,1,2);place(s,0,4);if(r.compareBoundaryPoints(how,s)!==-1)throw 'this end before the source end';
r.setEnd(next,2);s.setEnd(next,2);s.setStart(root,0);
if(r.compareBoundaryPoints(how,s)!==0)throw 'this end equal to the source end across containers';
if(r.startContainer!==text||r.startOffset!==1||r.endContainer!==next||r.endOffset!==2||s.startContainer!==root||s.startOffset!==0||s.endContainer!==next||s.endOffset!==2)throw 'comparison moved a boundary';
"#);
}
#[test]
fn range_comparison_doctype_of_another_root_reports_the_root_mismatch_not_its_kind(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var detached=document.createElement('div'),leaf=document.createTextNode('Other');detached.appendChild(leaf);
var s=document.createRange();s.setStart(leaf,1);s.setEnd(leaf,3);var type=document.doctype,caught=0;
if(s.isPointInRange(type,0)!==false||s.isPointInRange(type,999)!==false)throw 'a doctype of another root is only outside the range';
try{s.comparePoint(type,999);}catch(e){if(e instanceof DOMException&&e.name==='WrongDocumentError')caught++;}
try{s.comparePoint(type,0);}catch(e){if(e instanceof DOMException&&e.name==='WrongDocumentError')caught++;}
if(caught!==2)throw 'a doctype of another root reports the root mismatch';
if(s.startContainer!==leaf||s.startOffset!==1||s.endContainer!==leaf||s.endOffset!==3)throw 'point query moved a boundary';
"#);
}
#[test]
fn range_comparison_point_in_range_converts_the_offset_before_testing_the_root(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var other=document.createElement('div'),seen=0,s=document.createRange();s.selectNodeContents(root);
if(s.isPointInRange(other,{valueOf:function(){seen++;return 0;}})!==false||seen!==1)throw 'offset of a node in another root was not converted';
var sentinel={},caught=false;try{s.isPointInRange(other,{valueOf:function(){throw sentinel;}});}catch(e){caught=e===sentinel;}
if(!caught)throw 'offset conversion failure was hidden by the root test';
if(s.isPointInRange(other,{valueOf:function(){seen++;root.insertBefore(other,a);return 0;}})!==true||seen!==2||other.parentNode!==root)throw 'root was tested before the offset conversion';
if(s.startContainer!==root||s.startOffset!==0||s.endContainer!==root||s.endOffset!==3)throw 'live boundaries after the conversion';
"#);
}
#[test]
fn range_comparison_same_root_doctype_is_refused_before_its_offset_is_measured(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var type=document.doctype,caught=0,seen=0;
try{r.comparePoint(type,999);}catch(e){if(e instanceof DOMException&&e.name==='InvalidNodeTypeError')caught++;}
try{r.isPointInRange(type,999);}catch(e){if(e instanceof DOMException&&e.name==='InvalidNodeTypeError')caught++;}
try{r.comparePoint(type,{valueOf:function(){seen++;return 4294967295;}});}catch(e){if(e instanceof DOMException&&e.name==='InvalidNodeTypeError')caught++;}
try{r.isPointInRange(type,-1);}catch(e){if(e instanceof DOMException&&e.name==='InvalidNodeTypeError')caught++;}
if(caught!==4||seen!==1)throw 'doctype kind must be reported before its length';
try{r.comparePoint(text,999);}catch(e){if(e instanceof DOMException&&e.name==='IndexSizeError')caught++;}
if(caught!==5||r.startContainer!==text||r.startOffset!==1||r.endOffset!==3)throw 'length error for other kinds and unchanged boundaries';
"#);
}
#[test]
fn static_range_reads_inherited_accessor_fields_in_dictionary_order(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var log='',base={},middle=Object.create(base),init=Object.create(middle);
Object.defineProperty(base,'startOffset',{get:function(){log+='4';return 1;}});
Object.defineProperty(middle,'startContainer',{get:function(){log+='3';return text;}});
Object.defineProperty(base,'endOffset',{get:function(){log+='2';return 3;}});
Object.defineProperty(middle,'endContainer',{get:function(){log+='1';return text;}});
var fixed=new StaticRange(init);
if(log!=='1234')throw 'inherited accessors were read as '+log;
if(fixed.startContainer!==text||fixed.startOffset!==1||fixed.endContainer!==text||fixed.endOffset!==3||fixed.collapsed)throw 'inherited accessor values';
log='';var again=new StaticRange(init);if(log!=='1234'||again===fixed||again.endOffset!==3)throw 'each construction reads the fields again';
"#);
}
#[test]
fn static_range_missing_or_undefined_required_fields_after_the_first_are_type_errors(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
function refused(init){try{new StaticRange(init);}catch(e){return e instanceof TypeError;}return false;}
if(refused({endContainer:text,endOffset:3,startContainer:text,startOffset:1}))throw 'complete dictionary';
var cases=[
['endOffset',{endContainer:text,startContainer:text,startOffset:1},{endContainer:text,endOffset:undefined,startContainer:text,startOffset:1}],
['startContainer',{endContainer:text,endOffset:3,startOffset:1},{endContainer:text,endOffset:3,startContainer:undefined,startOffset:1}],
['startOffset',{endContainer:text,endOffset:3,startContainer:text},{endContainer:text,endOffset:3,startContainer:text,startOffset:undefined}]];
for(var item of cases){if(!refused(item[1]))throw 'missing '+item[0]+' was accepted';if(!refused(item[2]))throw 'undefined '+item[0]+' was accepted';}
"#);
 assert_eq!(p.state.ranges.len(),2);
}
#[test]
fn static_range_abrupt_field_read_keeps_earlier_author_effects(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var log='',sentinel={},caught=0,init={get endContainer(){log+='e';text.insertData(0,'X');return text;},get endOffset(){log+='o';return {valueOf:function(){log+='O';root.setAttribute('data-seen','yes');throw sentinel;}};},get startContainer(){log+='s';return text;},get startOffset(){log+='i';return 0;}};
try{new StaticRange(init);}catch(e){if(e===sentinel)caught++;}
if(caught!==1||log!=='eoO')throw 'conversion failure must stop later reads: '+log;
if(text.data!=='XA😀B'||root.getAttribute('data-seen')!=='yes'||r.startOffset!==2||r.endOffset!==4)throw 'effects before the conversion failure were lost';
log='';var later={get endContainer(){log+='e';return text;},get endOffset(){log+='o';return 0;},get startContainer(){log+='s';a.setAttribute('data-kept','yes');throw sentinel;},get startOffset(){log+='i';return 0;}};
try{new StaticRange(later);}catch(e){if(e===sentinel)caught++;}
if(caught!==2||log!=='eos'||a.getAttribute('data-kept')!=='yes')throw 'effects before the getter failure were lost: '+log;
var absent={get endContainer(){b.setAttribute('data-read','yes');return text;},endOffset:0};
try{new StaticRange(absent);}catch(e){if(e instanceof TypeError)caught++;}
if(caught!==3||b.getAttribute('data-read')!=='yes')throw 'effects before the missing field were lost';
"#);
 assert_eq!(p.state.ranges.len(),1);
}
#[test]
fn static_range_attr_start_container_alone_is_an_invalid_node_type(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var attr=document.createAttribute('title'),owned=a.getAttributeNode('id'),caught=0,seen=0;
for(var invalid of [attr,owned]){var init={endContainer:text,endOffset:0,startContainer:invalid,get startOffset(){seen++;return 0;}};try{new StaticRange(init);}catch(e){if(e instanceof DOMException&&e.name==='InvalidNodeTypeError')caught++;}}
if(caught!==2||seen!==2)throw 'an Attr start container alone must be refused after conversion';
var valid=new StaticRange({endContainer:text,endOffset:0,startContainer:text,startOffset:0});if(valid.startContainer!==text||!valid.collapsed)throw 'the same dictionary with a Text start';
"#);
}
#[test]
fn static_range_doctype_start_container_alone_is_an_invalid_node_type(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var caught=0,seen=0,init={endContainer:text,endOffset:0,startContainer:document.doctype,get startOffset(){seen++;return 0;}};
try{new StaticRange(init);}catch(e){if(e instanceof DOMException&&e.name==='InvalidNodeTypeError')caught++;}
if(caught!==1||seen!==1)throw 'a DocumentType start container alone must be refused after conversion';
var valid=new StaticRange({endContainer:text,endOffset:0,startContainer:text,startOffset:0});if(valid.startContainer!==text||!valid.collapsed)throw 'the same dictionary with a Text start';
"#);
}
#[test]
fn static_range_boundary_getters_stay_inherited_and_shared_with_live_ranges(){
 let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
function holder(object,name){while(object!==null){if(Object.getOwnPropertyDescriptor(object,name)!==undefined)return object;object=Object.getPrototypeOf(object);}return null;}
var names=['startContainer','startOffset','endContainer','endOffset','collapsed'],fixed=new StaticRange({startContainer:text,startOffset:1,endContainer:text,endOffset:3}),owners=[],getters=[];
for(var name of names){var owner=holder(StaticRange.prototype,name);
if(owner===null||owner===StaticRange.prototype||owner===Range.prototype||owner!==holder(Range.prototype,name))throw name+' is not inherited from the shared range interface';
if(Object.getOwnPropertyDescriptor(fixed,name)!==undefined||Object.getOwnPropertyDescriptor(r,name)!==undefined)throw name+' is an own property of a range';
var found=Object.getOwnPropertyDescriptor(owner,name);if(typeof found.get!=='function'||found.set!==undefined)throw name+' is not a read-only getter';
owners.push(owner);getters.push(found.get);}
if(getters[0].call(fixed)!==text||getters[1].call(fixed)!==1||getters[2].call(fixed)!==text||getters[3].call(fixed)!==3||getters[4].call(fixed)!==false)throw 'inherited getters read the fixed boundaries';
text.deleteData(0,1);root.removeChild(a);
for(var i=0;i<names.length;i++){if(holder(StaticRange.prototype,names[i])!==owners[i]||Object.getOwnPropertyDescriptor(owners[i],names[i]).get!==getters[i]||Object.getOwnPropertyDescriptor(fixed,names[i])!==undefined||Object.getOwnPropertyDescriptor(StaticRange.prototype,names[i])!==undefined)throw names[i]+' ownership changed after the tree changed';}
if(Object.getPrototypeOf(fixed)!==StaticRange.prototype||fixed.startContainer!==text||fixed.startOffset!==1||fixed.endContainer!==text||fixed.endOffset!==3||fixed.collapsed||r.startContainer!==root)throw 'fixed boundaries after the tree changed';
"#);
}
