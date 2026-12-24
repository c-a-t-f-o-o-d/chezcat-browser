//! Ordinary imports publish once with the actual destination document owner.
use super::*;
fn failure(message:&str)->(&'static str,String){("NotSupportedError",message.into())}
// LEGEND and OPTGROUP have no private native control payload.
// OPTION descendants retain their independent cloning/lifecycle admission.
fn needs_clone_hooks(tag:&str)->bool{matches!(tag,"script"|"link"|"img"|"iframe"|"frame"|"object"|"embed"|"input"|"textarea"|"select"|"option"|"button"|"form"|"fieldset"|"audio"|"video"|"source"|"canvas")}
enum CopyTarget{Existing(u32),New(DocumentNodes)}
impl Bridge<'_>{
 // Import validation checks access to each source. A document copy also reads
 // raw text, such as parsed style sheets, that scripts cannot address.
 fn copied_main_node(&self,source:u32)->Option<usize>{node_index(source).filter(|&node|node!=0&&node<self.doc.nodes.len()&&!self.inert_adopted_node(source))}
 fn import_children_count(&self,source:u32)->Option<usize>{if self.template_children_parked(source){return Some(0);}self.inert_children(source).map(<[u32]>::len).or_else(||self.copied_main_node(source).map(|n|self.doc.nodes[n].children.len()))}
 fn append_import_children(&self,source:u32,mut push:impl FnMut(u32)){if self.template_children_parked(source){return;}if let Some(children)=self.inert_children(source){for &child in children{push(child);}}else if let Some(index)=node_index(source){for &child in &self.doc.nodes[index].children{push(node_handle(child));}}}
 pub(in crate::scripting) fn validate_inert_document_import(&mut self,target:u32,source:u32,deep:bool)->Result<bool,(&'static str,String)>{
  if !self.inert_document(target){return Err(("TypeError","Import destination requires a genuine inert Document.".into()));}
  if self.attr_receiver(source){return Ok(false);}
  let mut templates=false;let mut pending=Vec::new();pending.try_reserve_exact(1).map_err(|_|failure("Cannot reserve import source validation."))?;pending.push((source,1usize));let mut visited=0usize;
  while let Some((handle,depth))=pending.pop(){visited=visited.checked_add(1).filter(|&n|n<=self.doc.nodes.len().saturating_add(self.inert_node_count()).saturating_add(1)).ok_or_else(||failure("Import source topology is inconsistent."))?;if depth>dom_tree::MAX_DOM_DEPTH{return Err(failure("Import source exceeds supported DOM depth."));}let template=self.template_receiver(handle);if template{templates=true;if deep{let Value::Host(content)=self.template_content(handle).map_err(|message|("NotSupportedError",message))?else{unreachable!()};pending.try_reserve(1).map_err(|_|failure("Cannot reserve template content validation."))?;pending.push((content,1));}}
   let inert=self.state.inert_documents.node(handle);let raw=match self.inert_import_source(handle){Some(ImportSource::Parsed{node,..})=>Some(node),Some(ImportSource::Element(tag))=>{if needs_clone_hooks(tag){return Err(failure("Importing this native element family requires its cloning hooks; no copy was published."));}None},Some(ImportSource::Text(_)|ImportSource::Fragment|ImportSource::Doctype(_)|ImportSource::ProcessingInstruction{..})=>None,None=>{let index=node_index(handle).filter(|&n|self.dom_accessible(n)).ok_or_else(||failure("This source node interface has no supported import backend."))?;if self.doc.native_focus.get()==Some(index)||self.forms.controls.contains_key(&index){return Err(failure("Importing native control/focus state requires its cloning hooks; no copy was published."));}Some(&self.doc.nodes[index])}};
   if let Some(raw)=raw{if raw.namespace==crate::html::Namespace::UnknownForeign{return Err(failure("Import requires actual namespace provenance."));}if let NodeKind::Element{tag,attrs,..}=&raw.kind{if raw.namespace==crate::html::Namespace::Html&&(needs_clone_hooks(tag)||attrs.iter().any(|a|a.name.html_is("is"))){return Err(failure("Importing this native element family requires its cloning/lifecycle hooks; no copy was published."));}}}
   if inert.is_some_and(|node|matches!(&node.kind,Kind::Document(_)|Kind::TemplateDocument{..})){return Err(failure("A Document cannot be imported."));}
   if deep{let count=self.import_children_count(handle).ok_or_else(||failure("Import source children are unavailable."))?;pending.try_reserve(count).map_err(|_|failure("Cannot reserve import descendant validation."))?;self.append_import_children(handle,|child|pending.push((child,depth+1)));}
  }Ok(templates)
 }
 /// Copy the active document with new identities, a new implementation and, when
 /// needed, a new template owner. The copy has no Window and loads nothing.
 pub(super) fn clone_loaded_document(&mut self,record:DocumentNodes,deep:bool)->Result<Value,String>{
  self.state.rebuild(self.doc)?;
  let templates=deep&&self.prepare_loaded_document_templates()?;
  let count=if deep{self.doc.nodes[0].children.len()}else{0};
  self.state.copies(count.checked_mul(size_of::<u32>()).ok_or("Document copy root overflow.")?)?;
  let mut roots=Vec::new();roots.try_reserve_exact(count).map_err(|_|"Cannot reserve document copy roots.")?;
  roots.extend(self.doc.nodes[0].children.iter().take(count).copied().map(node_handle));
  self.copy_into_inert_document(CopyTarget::New(record),&roots,deep,templates)
 }
 /// Every element family can be copied as data. Only names without a known
 /// namespace and trees beyond the DOM depth limit are refused.
 pub(super) fn validate_loaded_document_clone(&self)->Result<(),(&'static str,String)>{
  let maximum=self.doc.nodes.len().saturating_add(self.inert_node_count());let mut visited=0usize;
  let mut pending=Vec::new();pending.try_reserve_exact(1).map_err(|_|failure("Cannot reserve document copy validation."))?;pending.push((DOCUMENT,0usize));
  while let Some((handle,depth))=pending.pop(){
   visited=visited.checked_add(1).filter(|&n|n<=maximum).ok_or_else(||failure("Document copy source topology is inconsistent."))?;
   if depth>dom_tree::MAX_DOM_DEPTH{return Err(failure("Document copy exceeds supported DOM depth."));}
   if let Some(&content)=self.state.inert_documents.template_contents.get(&handle){pending.try_reserve(1).map_err(|_|failure("Cannot reserve document copy contents."))?;pending.push((content,0));}
   let raw=match self.inert_import_source(handle){Some(ImportSource::Parsed{node,..})=>Some(node),Some(_)=>None,None=>Some(self.doc.nodes.get(if handle==DOCUMENT{0}else{node_index(handle).ok_or_else(||failure("Document copy source is unavailable."))?}).ok_or_else(||failure("Document copy source is unavailable."))?)};
   if raw.is_some_and(|node|node.namespace==crate::html::Namespace::UnknownForeign){return Err(failure("Document cloning requires known namespace provenance; no document was published."));}
   // A parsed template host still lists its contents, which are copied too.
   if let Some(children)=self.inert_children(handle){pending.try_reserve(children.len()).map_err(|_|failure("Cannot reserve document copy descendants."))?;pending.extend(children.iter().map(|&child|(child,depth+1)));}
   else if let Some(node)=raw{pending.try_reserve(node.children.len()).map_err(|_|failure("Cannot reserve document copy descendants."))?;pending.extend(node.children.iter().map(|&child|(node_handle(child),depth+1)));}
  }
  Ok(())
 }
 // Lazy template contents must exist before any copied identity is planned.
 fn prepare_loaded_document_templates(&mut self)->Result<bool,String>{
  let count=self.doc.nodes[0].children.len();let mut templates=false;let mut pending=Vec::new();
  self.state.copies(count.checked_mul(size_of::<u32>()).ok_or("Document copy preparation overflow.")?)?;
  pending.try_reserve(count).map_err(|_|"Cannot reserve document copy preparation.")?;pending.extend(self.doc.nodes[0].children.iter().copied().map(node_handle));
  while let Some(handle)=pending.pop(){
   self.state.work(1)?;
   if self.template_receiver(handle){templates=true;let Value::Host(content)=self.template_content(handle)?else{unreachable!()};pending.try_reserve(1).map_err(|_|"Cannot reserve document copy contents.")?;pending.push(content);}
   let count=self.import_children_count(handle).ok_or("Document copy children are unavailable.")?;
   self.state.copies(count.checked_mul(size_of::<u32>()).ok_or("Document copy preparation overflow.")?)?;
   pending.try_reserve(count).map_err(|_|"Cannot reserve document copy descendants.")?;self.append_import_children(handle,|child|pending.push(child));
  }
  Ok(templates)
 }
 pub(in crate::scripting) fn import_into_inert_document(&mut self,target:u32,source:u32,deep:bool)->Result<Value,String>{
  let templates=self.validate_inert_document_import(target,source,deep).map_err(|(_,message)|message)?;if self.attr_receiver(source){return self.clone_attribute_node(source,Some(target));}
  self.copy_into_inert_document(CopyTarget::Existing(target),&[source],deep,templates)
 }
 fn copy_into_inert_document(&mut self,target:CopyTarget,roots:&[u32],deep:bool,templates:bool)->Result<Value,String>{
  let first=FIRST_ENTRY.checked_add(u32::try_from(self.state.inert_documents.entries.len()).map_err(|_|"Import identity count overflow.")?).ok_or("Import identity overflow.")?;let remaining=self.inert_remaining_entries();if remaining==0{return Err("Inert import entry allowance exhausted.".into());}
  #[derive(Clone,Copy)]enum Step{Document,Node{source:Option<u32>,owner:u32,parent:Option<u32>,depth:usize,host:Option<u32>},Owner{kind:crate::html::DocumentKind,implementation:u32},Implementation}
  let mut pending=Vec::new();pending.try_reserve_exact(roots.len().checked_add(4).ok_or("Import root count overflow.")?).map_err(|_|"Cannot reserve import traversal.")?;
  let(target,parent,kind,mut document)=match target{
   CopyTarget::Existing(target)=>(target,None,self.inert_document_kind_for_node(target).ok_or("Destination kind is unavailable.")?,None),
   CopyTarget::New(record)=>{pending.push(Step::Document);pending.push(Step::Implementation);(first,Some(first),record.kind,Some(record))},
  };
  let existing=if matches!(self.state.inert_documents.node(target).map(|n|&n.kind),Some(Kind::TemplateDocument{..})){Some(target)}else{self.state.inert_documents.template_documents.get(&target).copied()};let mut document_index=None;
  if roots.len()>remaining.saturating_sub(pending.len()){return Err("Inert import entry allowance exhausted.".into());}
  pending.extend(roots.iter().map(|&source|Step::Node{source:Some(source),owner:target,parent,depth:1,host:None}));
  let contents_owner=if templates{if let Some(owner)=existing{owner}else{let owner=first.checked_add(u32::try_from(pending.len()).map_err(|_|"Import template owner overflow.")?).ok_or("Import template owner overflow.")?;let implementation=owner.checked_add(1).ok_or("Import template implementation overflow.")?;pending.push(Step::Owner{kind,implementation});pending.push(Step::Implementation);document_index=Some((target,owner));owner}}else{target};if pending.len()>remaining{return Err("Inert import owner allowance exhausted.".into());}
  let mut staged=Vec::new();let mut payload=0usize;let mut links=Vec::new();
  while staged.len()<pending.len(){let handle=first.checked_add(u32::try_from(staged.len()).map_err(|_|"Import node count overflow.")?).ok_or("Import node handle overflow.")?;let step=pending[staged.len()];staged.try_reserve(1).map_err(|_|"Cannot reserve imported node records.")?;
   let(source,owner,parent,depth,host)=match step{Step::Document=>{
    let mut record=document.take().ok_or("Document copy record is unavailable.")?;record.implementation=first+1;
    let mut children=Vec::new();children.try_reserve_exact(roots.len()).map_err(|_|"Cannot reserve document copy children.")?;
    for(offset,&root)in roots.iter().enumerate(){let copy=first+2+offset as u32;children.push(copy);let node_type=self.inert_node_type(root).or_else(||node_index(root).and_then(|index|match self.doc.nodes[index].kind{NodeKind::Element{..}=>Some(1),NodeKind::DocumentType(_)=>Some(10),_=>None}));match node_type{Some(1)=>record.html=Some(copy),Some(10)=>record.doctype=Some(copy),_=>{}}}
    payload=payload.checked_add(record.owned_bytes()).and_then(|n|n.checked_add(children.capacity()*size_of::<u32>())).ok_or("Document copy payload overflow.")?;
    staged.push(Entry::Node(InertNode{kind:Kind::Document(record),owner:first,parent:None,children}));continue;},Step::Implementation=>{staged.push(Entry::Implementation);continue;},Step::Owner{kind,implementation}=>{staged.push(Entry::Node(InertNode{kind:Kind::TemplateDocument{kind,implementation,html:None,doctype:None},owner:handle,parent:None,children:Vec::new()}));continue;},Step::Node{source,owner,parent,depth,host}=>(source,owner,parent,depth,host)};if depth>dom_tree::MAX_DOM_DEPTH{return Err("Import exceeds supported DOM depth.".into());}
   let count=if deep{source.map(|s|self.import_children_count(s).ok_or("Import source children disappeared.")).transpose()?.unwrap_or(0)}else{0};let template=source.is_some_and(|source|self.template_receiver(source));let extra=count.checked_add(usize::from(template)).ok_or("Imported template count overflow.")?;if extra>remaining.saturating_sub(pending.len()){return Err("Inert import entry allowance exhausted.".into());}self.state.work(extra.saturating_add(1))?;self.state.copies(count.checked_mul(size_of::<u32>()).ok_or("Import child copy overflow.")?)?;let start=first.checked_add(u32::try_from(pending.len()).map_err(|_|"Import child count overflow.")?).ok_or("Import child handle overflow.")?;pending.try_reserve(extra).map_err(|_|"Cannot reserve import descendants.")?;if deep{if let Some(source)=source{self.append_import_children(source,|child|pending.push(Step::Node{source:Some(child),owner,parent:Some(handle),depth:depth+1,host:None}));}}
   let mut children=Vec::new();children.try_reserve_exact(count).map_err(|_|"Cannot reserve imported child links.")?;for offset in 0..count{children.push(start.checked_add(u32::try_from(offset).map_err(|_|"Imported child offset overflow.")?).ok_or("Imported child identity overflow.")?);}
   if template{let fragment=first.checked_add(u32::try_from(pending.len()).map_err(|_|"Import content offset overflow.")?).ok_or("Import content identity overflow.")?;let content=if deep{let Value::Host(content)=self.template_content(source.unwrap())?else{unreachable!()};Some(content)}else{None};links.try_reserve(1).map_err(|_|"Cannot reserve imported template links.")?;links.push((handle,fragment));pending.push(Step::Node{source:content,owner:if owner==target{contents_owner}else{owner},parent:None,depth:1,host:Some(handle)});}
   let kind=if host.is_some()||source.is_none()||source.is_some_and(|source|self.inert_node_type(source)==Some(11)){Kind::Fragment{template:host}}else{let source=source.unwrap();if let Some(node)=self.state.inert_documents.node(source){let work=match &node.kind{Kind::Element(s)=>s.len(),Kind::Text(s)=>s.used_bytes(),Kind::Doctype(d)=>d.used_bytes(),Kind::ProcessingInstruction{target,data}=>target.len().saturating_add(data.used_bytes()),_=>0};self.state.copies(work)?;match &self.state.inert_documents.node(source).unwrap().kind{Kind::Element(s)=>Kind::Element(script_clone_node::copy_text(s)?),Kind::Text(s)=>Kind::Text(s.try_clone()?),Kind::Doctype(d)=>Kind::Doctype(d.try_clone()?),Kind::ProcessingInstruction{target,data}=>Kind::ProcessingInstruction{target:script_clone_node::copy_text(target)?,data:data.try_clone()?},Kind::Fragment{..}=>Kind::Fragment{template:host},Kind::Parsed{source,..}=>Kind::Parsed{source:*source,initial_template:None},_=>return Err("Unsupported imported document node.".into())}}else{let index=self.copied_main_node(source).ok_or("Import source is unavailable.")?;if matches!(self.doc.nodes[index].kind,NodeKind::DocumentFragment){Kind::Fragment{template:host}}else{Kind::Parsed{source:ParsedSource::Loaded(index),initial_template:None}}}};
   let owned=match &kind{Kind::Element(s)=>s.capacity(),Kind::Text(s)=>s.capacity(),Kind::Doctype(d)=>d.capacity(),Kind::ProcessingInstruction{target,data}=>target.capacity().saturating_add(data.capacity()),_=>0};payload=payload.checked_add(owned).and_then(|n|n.checked_add(children.capacity()*size_of::<u32>())).ok_or("Imported payload overflow.")?;staged.push(Entry::Node(InertNode{kind,owner,parent,children}));
  }
  // A large document copy keeps inert identities. The page's remaining native
  // slots stay available for its own nodes.
  let slots=self.state.node_limit.saturating_sub(self.doc.nodes.len().saturating_add(self.state.blank_frame_nodes));
  let reserve=parent.is_none()||staged.len()<=slots/4;
  self.publish_inert_batch_with_document(first,staged,Vec::new(),payload,links,reserve,document_index)
 }

}

#[cfg(test)]
#[path="script_inert_document_import_storage_tests.rs"]
mod storage_tests;

#[cfg(test)]
#[path="script_inert_template_import_storage_tests.rs"]
mod template_storage_tests;
