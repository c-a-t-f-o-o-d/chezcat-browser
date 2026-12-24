//! Owned inert Document copies join the existing unpublished clone reservation.
use super::*;
#[cfg(test)]
mod storage_tests{
 use super::*;
 fn document_record(bridge:&Bridge<'_>,handle:u32)->(u32,bool,crate::html::DocumentKind,bool){
  let Kind::Document(record)=&bridge.state.inert_documents.node(handle).unwrap().kind else{panic!("document record")};
  (record.origin,record.allow_declarative_shadow_roots,record.kind,record.xml_interface)
 }
 #[test]
 fn document_clone_records_origin_and_declarative_root_state_from_each_source(){
  let mut doc=crate::html::parse("<!doctype html><html><body><p>x</p></body></html>");doc.scripting_enabled=true;let mut forms=Forms::new(&doc);let mut page=Page::new();
  page.set_location(&crate::navigation::address("https://clone.test/",&crate::navigation::Location::home()).unwrap());assert_eq!(page.start(&mut doc,&mut forms,&[]).errors,0);
  assert_eq!(page.console_eval(&mut doc,&mut forms,"var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);").errors,0);
  let mut b=Bridge{doc:&mut doc,forms:&mut forms,state:&mut page.state};
  let Value::Host(xml)=b.create_xml_document(MAIN_IMPLEMENTATION,&[Value::Null,Value::String(String::new())]).unwrap()else{panic!("XML")};
  let Value::Host(parsed)=b.parse_inert_document(&[Value::String("<p>x".into()),Value::String("text/html".into())]).unwrap()else{panic!("parsed")};
  let Value::Host(generic)=b.create_generic_document().unwrap()else{panic!("generic")};
  let html=crate::html::DocumentKind::Html;let xml_kind=crate::html::DocumentKind::Xml;let child=512;
  for(source,expected)in[(DOCUMENT,(WINDOW,true,html,false)),(child+1,(child,true,html,false)),(xml,(WINDOW,false,xml_kind,true)),(parsed,(WINDOW,false,html,false)),(generic,(WINDOW,false,xml_kind,false))]{for deep in[true,false]{
   let Value::Host(copy)=b.clone_node(source,deep).unwrap()else{panic!("copy")};assert_eq!(document_record(&b,copy),expected);
   let Value::Host(again)=b.clone_node(copy,deep).unwrap()else{panic!("second copy")};assert_eq!(document_record(&b,again),expected);
  }}
 }
 #[test]
 fn document_clone_of_a_large_page_leaves_native_slots_for_the_page(){
  let mut doc=crate::html::parse(&format!("<!doctype html><html><body>{}</body></html>","<p>x</p>".repeat(100)));doc.scripting_enabled=true;let mut forms=Forms::new(&doc);let mut page=Page::new();assert_eq!(page.start(&mut doc,&mut forms,&[]).errors,0);
  let mut b=Bridge{doc:&mut doc,forms:&mut forms,state:&mut page.state};let nodes=b.doc.nodes.len();
  b.state.node_limit=nodes+300;let Value::Host(copy)=b.clone_node(DOCUMENT,true).unwrap()else{panic!("large copy")};assert_eq!(b.doc.nodes.len(),nodes);
  let root=b.inert_children(copy).unwrap()[1];assert!(root>=FIRST_ENTRY);let body=b.inert_children(root).unwrap()[1];assert_eq!(b.inert_children(body).unwrap().len(),100);
  b.state.node_limit=nodes+4000;let Value::Host(_)=b.clone_node(DOCUMENT,true).unwrap()else{panic!("small copy")};assert!(b.doc.nodes.len()>nodes);
 }
 #[test]
 fn document_clone_exact_header_storage_modes_and_without_native_slots_keep_real_records(){
  let mut doc=crate::html::parse("<!doctype html><html><body></body></html>");doc.scripting_enabled=true;let mut forms=Forms::new(&doc);let mut page=Page::new();assert_eq!(page.start(&mut doc,&mut forms,&[]).errors,0);
  let mut b=Bridge{doc:&mut doc,forms:&mut forms,state:&mut page.state};let Value::Host(empty)=b.create_xml_document(MAIN_IMPLEMENTATION,&[Value::Null,Value::String(String::new())]).unwrap()else{panic!("empty XML")};let before=(b.state.retained,b.state.inert_documents.backing_bytes(),b.doc.nodes.len());
  let Value::Host(copy)=b.clone_inert_document(empty,false,true).unwrap()else{panic!("real copy")};let Kind::Document(record)=&b.state.inert_documents.node(copy).unwrap().kind else{unreachable!()};let payload=record.url.capacity()+record.base_url_override.as_ref().unwrap().capacity();assert_eq!(record.kind,crate::html::DocumentKind::Xml);assert_eq!(record.mode,crate::html::DocumentMode::NoQuirks);assert_eq!(b.state.retained-before.0,payload+b.state.inert_documents.backing_bytes()-before.1);assert_eq!(b.doc.nodes.len(),before.2);
  let Value::Host(parsed)=b.parse_inert_document(&[Value::String("<!doctype html PUBLIC \"-//W3C//DTD HTML 4.01 Transitional//EN\" \"original\"><html><head></head><body></body></html>".into()),Value::String("text/html".into())]).unwrap()else{panic!("parsed document")};let Value::Host(parsed_copy)=b.clone_inert_document(parsed,true,true).unwrap()else{panic!("mode copy")};for handle in [parsed,parsed_copy]{let Kind::Document(record)=&b.state.inert_documents.node(handle).unwrap().kind else{unreachable!()};assert_eq!(record.mode,crate::html::DocumentMode::LimitedQuirks);assert_eq!(record.kind,crate::html::DocumentKind::Html);}
  let Value::Host(xml)=b.create_xml_document(MAIN_IMPLEMENTATION,&[Value::String("urn:original".into()),Value::String("Root".into())]).unwrap()else{panic!("XML")};let Value::Host(part)=b.create_cdata_section(xml,&[Value::String("data".into())]).unwrap()else{panic!("CDATA")};let Kind::Document(record)=&b.state.inert_documents.node(xml).unwrap().kind else{unreachable!()};let root=record.html.unwrap();b.mutate_inert_children(root,"appendChild",&[Value::Host(part)]).unwrap();b.state.node_limit=b.doc.nodes.len();let nodes=b.doc.nodes.len();
  let Value::Host(copy)=b.clone_inert_document(xml,true,true).unwrap()else{panic!("actual inert fallback")};let root=b.inert_children(copy).unwrap()[0];let part=b.inert_children(root).unwrap()[0];assert_eq!(b.doc.nodes.len(),nodes);assert!(node_index(part).is_none());assert_eq!(b.inert_node_type(part),Some(4));assert_eq!(b.state.inert_documents.node(root).unwrap().owner,copy);assert_eq!(b.state.inert_documents.node(part).unwrap().owner,copy);assert_eq!(b.inert_text_value(part).unwrap(),"data");
  let before=(b.state.retained,b.state.inert_documents.entries.len(),b.state.inert_documents.generated.len(),b.state.inert_documents.adopted.len(),b.doc.nodes.len());b.state.copy_work=0;assert!(b.clone_inert_document(xml,true,true).is_err());assert_eq!((b.state.retained,b.state.inert_documents.entries.len(),b.state.inert_documents.generated.len(),b.state.inert_documents.adopted.len(),b.doc.nodes.len()),before);b.state.copy_work=b.state.limits.copy_bytes;assert!(b.clone_inert_document(xml,true,true).is_ok());
 }
}
#[cfg(test)]
#[path="script_document_template_clone_storage_tests.rs"]
mod template_storage_tests;
fn copy_content_type(value:&std::borrow::Cow<'static,str>)->Result<std::borrow::Cow<'static,str>,String>{
 Ok(match value{std::borrow::Cow::Borrowed(text)=>std::borrow::Cow::Borrowed(*text),std::borrow::Cow::Owned(text)=>std::borrow::Cow::Owned(script_clone_node::copy_text(text)?)})
}
impl Bridge<'_>{
 /// The active document or an accessible child document, never a detached one.
 pub(in crate::scripting) fn loaded_document(&self,object:u32)->bool{object==DOCUMENT||self.active_frame_document(object)}
 /// Copy document metadata for a new inert Document. Its origin is the source's,
 /// and the effective base is a snapshot that later source changes cannot reach.
 pub(in crate::scripting) fn clone_loaded_document_node(&mut self,object:u32,deep:bool)->Result<Value,String>{
  self.native_node_access(object).map_err(|(_,message)|message)?;
  let Value::String(base)=self.node_base_uri_get(object)?else{return Err("Document clone base URL is unavailable.".into());};
  let frame=self.frame_contains_node(object).map(|(owner,_)|owner);
  let(kind,mode,encoding,origin)=if let Some(owner)=frame{let source=self.contains_child_document(owner)?;(source.kind,source.mode,source.encoding,owner)}else{(self.doc.kind,self.doc.mode,self.doc.encoding,WINDOW)};
  let content_type=if frame.is_some()||self.doc.content_type=="text/html"{std::borrow::Cow::Borrowed("text/html")}else{self.state.copies(self.doc.content_type.len())?;std::borrow::Cow::Owned(script_clone_node::copy_text(&self.doc.content_type)?)};
  let url=if frame.is_some()||self.state.location.is_none(){self.state.copies("about:blank".len())?;script_clone_node::copy_text("about:blank")?}else{let Value::String(url)=self.location_property("href")?else{return Err("Document clone URL is unavailable.".into());};url};
  let record=DocumentNodes{xml_interface:false,kind,mode,content_type,encoding,origin,allow_declarative_shadow_roots:true,implementation:0,doctype:None,url,base_url_override:Some(base),html:None,head:None,body:None,title:String::new()};
  match frame{None=>self.clone_loaded_document(record,deep),Some(owner)=>self.clone_child_document(owner,record,deep)}
 }
 // An initial child document has its own small tree, without templates.
 fn clone_child_document(&mut self,owner:u32,mut record:DocumentNodes,deep:bool)->Result<Value,String>{
  let count=if deep{self.contains_child_document(owner)?.nodes.len()}else{1};
  let first=FIRST_ENTRY.checked_add(u32::try_from(self.state.inert_documents.entries.len()).map_err(|_|"Document clone identity overflow.")?).ok_or("Document clone handle overflow.")?;
  if count>=self.inert_remaining_entries(){return Err("Document clone identity backing allowance exhausted.".into());}
  let source_base=self.state.inert_documents.generated.len();self.state.work(count)?;
  // The implementation takes the second identity, before all descendants.
  let handle=|index:usize|if index==0{first}else{first+1+index as u32};
  let mut parents=Vec::new();parents.try_reserve_exact(count).map_err(|_|"Cannot reserve child document edges.")?;parents.resize(count,None);
  let mut staged=Vec::new();staged.try_reserve_exact(count+1).map_err(|_|"Cannot reserve child document identities.")?;
  let mut sources=Vec::new();sources.try_reserve_exact(count-1).map_err(|_|"Cannot reserve child document records.")?;
  let mut payload=record.owned_bytes();
  for index in 0..count{
   let raw=&self.contains_child_document(owner)?.nodes[index];let links=if deep{raw.children.len()}else{0};
   let mut cost=copied_node_bytes(raw).checked_add(links*size_of::<u32>()).ok_or("Child document copy overflow.")?;
   if let NodeKind::Element{tag,href,..}=&raw.kind{cost=cost.checked_add(tag.len()+href.as_ref().map_or(0,String::len)).ok_or("Child document copy overflow.")?;}
   self.state.copies(cost)?;
   let raw=&self.contains_child_document(owner)?.nodes[index];
   let mut children=Vec::new();children.try_reserve_exact(links).map_err(|_|"Cannot reserve child document links.")?;
   for &child in raw.children.iter().take(links){if child<=index||child>=count||parents[child].is_some(){return Err("Child document topology is inconsistent.".into());}parents[child]=Some(handle(index));children.push(handle(child));}
   payload=payload.checked_add(children.capacity()*size_of::<u32>()).ok_or("Child document payload overflow.")?;
   if index==0{
    for &child in raw.children.iter().take(links){match self.contains_child_document(owner)?.nodes[child].kind{NodeKind::Element{..}=>record.html=Some(handle(child)),NodeKind::DocumentType(_)=>record.doctype=Some(handle(child)),_=>{}}}
    record.implementation=first+1;
    let empty=DocumentNodes{url:String::new(),content_type:std::borrow::Cow::Borrowed(""),base_url_override:None,title:String::new(),..record};
    staged.push(Entry::Node(InertNode{kind:Kind::Document(std::mem::replace(&mut record,empty)),owner:first,parent:None,children}));staged.push(Entry::Implementation);continue;
   }
   if raw.namespace==crate::html::Namespace::UnknownForeign{return Err("Document cloning requires known namespace provenance; no document was published.".into());}
   let node=Node{kind:script_clone_node::copy_node_kind(&raw.kind)?,namespace:raw.namespace,children:Vec::new()};
   let mut bytes=node_bytes(&node)+size_of::<Node>()+2*size_of::<usize>();if let NodeKind::Element{tag,href,..}=&node.kind{bytes+=tag.capacity()+href.as_ref().map_or(0,String::capacity);}
   payload=payload.checked_add(bytes).ok_or("Child document payload overflow.")?;
   staged.push(Entry::Node(InertNode{kind:Kind::Parsed{source:ParsedSource::Generated(source_base+sources.len()),initial_template:None},owner:first,parent:parents[index],children}));
   sources.push(GeneratedNode{node:std::rc::Rc::new(node),unsafe_nonce:false,control:None});
  }
  self.publish_inert_batch_with_document(first,staged,sources,payload,Vec::new(),true,None)
 }
 pub(in crate::scripting) fn validate_document_clone(&self,object:u32,deep:bool)->Result<(),(&'static str,String)>{
  if object==DOCUMENT{return if deep{self.validate_loaded_document_clone()}else{Ok(())};}
  if !deep||!self.inert_document_children_receiver(object){return Ok(());}
  let failure=|message:&str|("NotSupportedError",message.to_owned());
  let mut pending=Vec::new();pending.try_reserve_exact(1).map_err(|_|failure("Cannot reserve document clone validation root."))?;pending.push(object);
  let mut visited=0usize;
  while let Some(node)=pending.pop(){
   let maximum=self.state.inert_documents.entries.len().saturating_add(self.state.inert_documents.adopted.len());visited=visited.checked_add(1).filter(|&count|count<=maximum).ok_or_else(||failure("Document clone source topology is inconsistent."))?;
   if let Some(&content)=self.state.inert_documents.template_contents.get(&node){pending.try_reserve(1).map_err(|_|failure("Cannot reserve document template validation."))?;pending.push(content);}
   if matches!(self.inert_import_source(node),Some(ImportSource::Parsed{node:Node{namespace:crate::html::Namespace::UnknownForeign,..},..})){return Err(failure("Document cloning requires known namespace provenance; no document was published."));}
   let children=self.inert_children(node).ok_or_else(||failure("Document clone validation node is unavailable."))?;
   pending.try_reserve(children.len()).map_err(|_|failure("Cannot reserve document clone validation traversal."))?;pending.extend(children.iter().rev().copied());
  }
  Ok(())
 }
 pub(super) fn first_inert_base_element(&mut self,owner:u32)->Result<Option<u32>,String>{
  self.state.copies(size_of::<u32>())?;
  let mut pending=Vec::new();pending.try_reserve_exact(1).map_err(|_|"Cannot reserve base traversal root.")?;pending.push(owner);
  let maximum=self.state.inert_documents.entries.len().saturating_add(self.state.inert_documents.adopted.len());let mut visited=0usize;
  while let Some(handle)=pending.pop(){
   visited=visited.checked_add(1).filter(|&count|count<=maximum).ok_or("Cyclic inert base topology.")?;self.state.work(1)?;
   if matches!(self.inert_import_source(handle),Some(ImportSource::Parsed{node:Node{namespace:crate::html::Namespace::UnknownForeign,..},..})){return Err("Inert base lookup requires known namespace provenance.".into());}
   let html_name=match self.inert_import_source(handle){Some(ImportSource::Element(name))=>Some(name),Some(ImportSource::Parsed{node:Node{kind:NodeKind::Element{tag,..},namespace:crate::html::Namespace::Html,..},..})=>Some(tag.as_str()),_=>None};
   let is_base=html_name==Some("base");
   if is_base{self.state.work(self.inert_element_attributes(handle).map_or(0,|attrs|attrs.len()))?;}
   if is_base&&self.inert_element_attributes(handle).is_some_and(|attrs|attrs.iter().any(|attr|attr.name.html_is("href"))){return Ok(Some(handle));}
   let children=self.inert_children(handle).ok_or("Inert base traversal node is missing.")?;let count=children.len();self.state.work(count)?;self.state.copies(count.checked_mul(size_of::<u32>()).ok_or("Inert base traversal copy overflow.")?)?;
   let children=self.inert_children(handle).unwrap();pending.try_reserve(count).map_err(|_|"Cannot reserve base traversal children.")?;pending.extend(children.iter().rev().copied());
  }
  Ok(None)
 }
 fn prepare_document_clone_sources(&mut self,object:u32)->Result<(),String>{
  let mut pending=Vec::new();pending.try_reserve_exact(1).map_err(|_|"Cannot reserve document source preparation.")?;pending.push(object);let mut visited=0usize;
  while let Some(source)=pending.pop(){
   let maximum=self.state.inert_documents.entries.len().saturating_add(self.state.inert_documents.adopted.len());visited=visited.checked_add(1).filter(|&n|n<=maximum).ok_or("Cyclic document source preparation.")?;self.state.work(1)?;
   // Native lazy contents must exist before any clone identity is planned.
   if self.template_receiver(source){let Value::Host(content)=self.template_content(source)?else{unreachable!()};pending.try_reserve(1).map_err(|_|"Cannot reserve document source contents.")?;pending.push(content);}
   let count=self.inert_children(source).ok_or("Document source children unavailable.")?.len();self.state.copies(count.checked_mul(size_of::<u32>()).ok_or("Document source preparation overflow.")?)?;pending.try_reserve(count).map_err(|_|"Cannot reserve document source descendants.")?;pending.extend_from_slice(self.inert_children(source).unwrap());
  }Ok(())
 }
 pub(super) fn clone_inert_document(&mut self,object:u32,deep:bool,reserve_slots:bool)->Result<Value,String>{
  if deep{self.prepare_document_clone_sources(object)?;}
  self.validate_document_clone(object,deep).map_err(|(_,message)|message)?;
  let Value::String(base)=self.inert_node_base_uri(object)?else{return Err("Document clone base URL is unavailable.".into());};
  let encoding=self.inert_document_encoding(object);
  let(kind,xml_interface,mode,content_type,url,origin,allow_declarative_shadow_roots)=match &self.state.inert_documents.node(object).ok_or("Missing source Document.")?.kind{Kind::Document(record)=>{let bytes=record.url.len()+record.content_type.len();let(kind,interface,mode,origin,declarative)=(record.kind,record.xml_interface,record.mode,record.origin,record.allow_declarative_shadow_roots);self.state.copies(bytes)?;let Kind::Document(record)=&self.state.inert_documents.node(object).unwrap().kind else{unreachable!()};(kind,interface,mode,copy_content_type(&record.content_type)?,script_clone_node::copy_text(&record.url)?,origin,declarative)},Kind::TemplateDocument{kind,..}=>{let kind=*kind;self.state.copies("about:blank".len())?;(kind,false,crate::html::DocumentMode::NoQuirks,std::borrow::Cow::Borrowed("application/xml"),script_clone_node::copy_text("about:blank")?,WINDOW,false)},_=>return Err("Document clone requires a represented Document.".into())};
  let remaining=self.inert_remaining_entries();if remaining<2{return Err("Document clone identity backing allowance exhausted.".into());}
  let first=FIRST_ENTRY.checked_add(u32::try_from(self.state.inert_documents.entries.len()).map_err(|_|"Document clone identity overflow.")?).ok_or("Document clone handle overflow.")?;
  let initial=if deep{self.inert_children(object).unwrap().len()}else{0};if initial>remaining-2{return Err("Document clone child identity allowance exhausted.".into());}
  #[derive(Clone,Copy)]enum Step{Node{source:u32,parent:Option<u32>,source_parent:Option<u32>,owner:u32,source_owner:u32,host:Option<u32>},Owner{implementation:u32},Implementation}
  let mut document_index=None;let mut links=Vec::new();
  let mut pending=Vec::new();pending.try_reserve_exact(initial).map_err(|_|"Cannot reserve document clone traversal.")?;
  let mut children=Vec::new();children.try_reserve_exact(initial).map_err(|_|"Cannot reserve document clone root links.")?;
  self.state.work(initial)?;self.state.copies(initial.checked_mul(2*size_of::<u32>()).ok_or("Document clone child initialization overflow.")?)?;
  for (offset,&child) in self.inert_children(object).unwrap().iter().take(initial).enumerate(){pending.push(Step::Node{source:child,parent:Some(first),source_parent:Some(object),owner:first,source_owner:object,host:None});children.push(first+2+offset as u32);}
  let mut payload=url.capacity().checked_add(base.capacity()).and_then(|n|n.checked_add(if let std::borrow::Cow::Owned(text)=&content_type{text.capacity()}else{0})).and_then(|n|n.checked_add(children.capacity()*size_of::<u32>())).ok_or("Document clone payload overflow.")?;
  let mut staged=Vec::new();staged.try_reserve_exact(2).map_err(|_|"Cannot reserve document clone identities.")?;
  staged.push(Entry::Node(InertNode{kind:Kind::Document(DocumentNodes{xml_interface,kind,mode,content_type,encoding,origin,allow_declarative_shadow_roots,url,base_url_override:Some(base),implementation:first+1,doctype:None,html:None,head:None,body:None,title:String::new()}),owner:first,parent:None,children}));staged.push(Entry::Implementation);
  let mut at=0usize;
  while let Some(&step)=pending.get(at){
   let handle=first+2+at as u32;staged.try_reserve(1).map_err(|_|"Cannot reserve document clone descendant record.")?;
   let(source,parent,source_parent,owner,source_owner,host)=match step{
    Step::Owner{implementation}=>{staged.push(Entry::Node(InertNode{kind:Kind::TemplateDocument{kind,implementation,html:None,doctype:None},owner:handle,parent:None,children:Vec::new()}));at+=1;continue;},
    Step::Implementation=>{staged.push(Entry::Implementation);at+=1;continue;},
    Step::Node{source,parent,source_parent,owner,source_owner,host}=>(source,parent,source_parent,owner,source_owner,host),
   };
   let node=self.state.inert_documents.node(source).filter(|node|node.owner==source_owner&&node.parent==source_parent).ok_or("Document clone source owner or edge is inconsistent.")?;
   let count=node.children.len();let copy=match &node.kind{Kind::Element(name)=>name.len(),Kind::Text(data)=>data.used_bytes(),Kind::Doctype(data)=>data.used_bytes(),Kind::ProcessingInstruction{target,data}=>target.len().checked_add(data.used_bytes()).ok_or("Document clone character size overflow.")?,_=>0};
   self.state.work(count.saturating_add(1))?;self.state.copies(copy.checked_add(count.checked_mul(2*size_of::<u32>()).ok_or("Document clone edges overflow.")?).ok_or("Document clone copy size overflow.")?)?;
   let template=self.template_receiver(source);
   if template&&document_index.is_none(){
    if remaining.saturating_sub(2+pending.len())<2{return Err("Document template owner allowance exhausted.".into());}
    pending.try_reserve(2).map_err(|_|"Cannot reserve document template owner.")?;let associated=first+2+pending.len() as u32;pending.push(Step::Owner{implementation:associated+1});pending.push(Step::Implementation);document_index=Some((first,associated));
   }
   let extra=count.checked_add(usize::from(template)).ok_or("Document template descendant count overflow.")?;
   if extra>remaining.saturating_sub(2+pending.len()){return Err("Document clone descendant identity allowance exhausted.".into());}
   pending.try_reserve(extra).map_err(|_|"Cannot reserve document clone descendant traversal.")?;
   let child_start=first+2+pending.len() as u32;
   let node=self.state.inert_documents.node(source).unwrap();let mut children=Vec::new();children.try_reserve_exact(count).map_err(|_|"Cannot reserve cloned child links.")?;children.extend(child_start..child_start+count as u32);pending.extend(node.children.iter().map(|&child|Step::Node{source:child,parent:Some(handle),source_parent:Some(source),owner,source_owner,host:None}));
   if template{
    let Value::Host(content)=self.template_content(source)?else{unreachable!()};let content_owner=self.state.inert_documents.node(content).ok_or("Document template content is missing.")?.owner;
    let fragment=first+2+pending.len() as u32;links.try_reserve(1).map_err(|_|"Cannot reserve document template content index.")?;links.push((handle,fragment));
    pending.push(Step::Node{source:content,parent:None,source_parent:None,owner:if owner==first{document_index.unwrap().1}else{owner},source_owner:content_owner,host:Some(handle)});
   }
   let node=self.state.inert_documents.node(source).unwrap();
   let kind=match &node.kind{
    Kind::Fragment{..}=>Kind::Fragment{template:host},Kind::Element(name)=>Kind::Element(script_clone_node::copy_text(name)?),Kind::Text(data)=>Kind::Text(data.try_clone()?),Kind::Doctype(data)=>Kind::Doctype(data.try_clone()?),Kind::ProcessingInstruction{target,data}=>Kind::ProcessingInstruction{target:script_clone_node::copy_text(target)?,data:data.try_clone()?},Kind::Parsed{source,..}=>Kind::Parsed{source:*source,initial_template:None},_=>return Err("Unsupported node kind in Document clone source.".into()),
   };
   let owned=match &kind{Kind::Element(name)=>name.capacity(),Kind::Text(data)=>data.capacity(),Kind::Doctype(data)=>data.capacity(),Kind::ProcessingInstruction{target,data}=>target.capacity().checked_add(data.capacity()).ok_or("Document clone owned character size overflow.")?,_=>0};
   payload=payload.checked_add(owned).and_then(|n|n.checked_add(children.capacity()*size_of::<u32>())).ok_or("Document clone descendant payload overflow.")?;
   if parent==Some(first){let node_type=self.inert_node_type(source);let Entry::Node(doc)=&mut staged[0]else{unreachable!()};let Kind::Document(record)=&mut doc.kind else{unreachable!()};match node_type{Some(1)=>record.html=Some(handle),Some(10)=>record.doctype=Some(handle),_=>{}}}
   staged.push(Entry::Node(InertNode{kind,owner,parent,children}));at+=1;
  }
  self.publish_inert_batch_with_document(first,staged,Vec::new(),payload,links,reserve_slots,document_index)
 }
}
