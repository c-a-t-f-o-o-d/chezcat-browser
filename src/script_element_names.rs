//! Native names and namespace values read their actual owned records.
use super::*;
use crate::html::{DocumentKind,ExpandedElementName,Namespace};
use crate::html::element_names::{self,NamespaceRef};

pub(in crate::scripting) const LOOKUP_URI:&str="\0Node.lookupNamespaceURI";
pub(in crate::scripting) const LOOKUP_PREFIX:&str="\0Node.lookupPrefix";
pub(in crate::scripting) fn namespace_method(method:&str)->bool{matches!(method,DEFAULT_METHOD|LOOKUP_URI|LOOKUP_PREFIX)}
pub(in crate::scripting) const DEFAULT_METHOD:&str="\0Node.isDefaultNamespace";
pub(in crate::scripting) fn property(name:&str)->bool{matches!(name,"tagName"|"nodeName"|"localName"|"namespaceURI"|"prefix")}
fn result_bytes(class:Namespace,tag:&str,names:&[ExpandedElementName],property:&str)->Result<usize,String>{
    let namespace=element_names::namespace(class,names)?;
    Ok(match property {
        "namespaceURI"=>match namespace{NamespaceRef::Null=>0,NamespaceRef::Static(uri)=>uri.len(),NamespaceRef::Owned(uri)=>uri.logical_bytes()},
        "prefix"=>element_names::prefix(class,names)?.map_or(0,DomString::logical_bytes),
        "localName"=>element_names::local(class,tag,names)?.logical_bytes(),
        _=>{let prefix=element_names::prefix(class,names)?;let local=element_names::local(class,tag,names)?;if element_names::raw_name(names){prefix.map_or(0,DomString::utf16_len).checked_add(usize::from(prefix.is_some())).and_then(|n|n.checked_add(local.code_units().count())).and_then(|n|n.checked_mul(2)).ok_or("Qualified raw element name size overflow.")?}else{tag.len().checked_add(prefix.map_or(0,|p|p.len()+1)).ok_or("Qualified element name size overflow.")?}},
    })
}
fn copy_value(class:Namespace,tag:&str,names:&[ExpandedElementName],property:&str,kind:DocumentKind)->Result<Value,String>{
    match property {
        "namespaceURI"=>return match element_names::namespace(class,names)?{NamespaceRef::Null=>Ok(Value::Null),NamespaceRef::Static(uri)=>Ok(Value::String(script_clone_node::copy_text(uri)?)),NamespaceRef::Owned(uri)=>Bridge::dom_string_copy(uri)},
        "prefix"=>return element_names::prefix(class,names)?.map_or(Ok(Value::Null),|prefix|Bridge::dom_string_copy(prefix)),
        "localName"=>return match element_names::local(class,tag,names)?{crate::dom_string::DomStringRef::Scalar(s)=>script_clone_node::copy_text(s).map(Value::String),crate::dom_string::DomStringRef::Raw(u)=>{let mut units=Vec::new();units.try_reserve_exact(u.len()).map_err(|_|"Cannot reserve local element name units.")?;units.extend_from_slice(u);Ok(Value::StringUnits(units))}},
        _=>{},
    }
    let prefix=element_names::prefix(class,names)?;
    let bytes=result_bytes(class,tag,names,property)?;
    let uppercase=class==Namespace::Html&&kind==DocumentKind::Html;
    if element_names::raw_name(names){let local=element_names::local(class,tag,names)?;let mut units=Vec::new();units.try_reserve_exact(bytes/2).map_err(|_|"Cannot reserve qualified element name units.")?;let upper=|u:u16|if uppercase&&(0x61..=0x7a).contains(&u){u-0x20}else{u};if let Some(prefix)=prefix{units.extend(prefix.code_units().map(upper));units.push(0x3a);}units.extend(local.code_units().map(upper));return Ok(Value::StringUnits(units));}
    let mut value=String::new();value.try_reserve_exact(bytes).map_err(|_|"Cannot reserve qualified element name.")?;
    if let Some(prefix)=prefix{if uppercase{value.extend(prefix.chars().map(|ch|ch.to_ascii_uppercase()));}else{value.push_str(prefix);}value.push(':');}
    if uppercase{value.extend(tag.chars().map(|ch|ch.to_ascii_uppercase()));}else{value.push_str(tag);}
    Ok(Value::String(value))
}
impl Bridge<'_>{
    pub(in crate::scripting) fn create_expanded_element(&mut self,owner:u32,args:&[Value])->Result<Value,String>{
        let namespace=args.first().ok_or("createElementNS requires two arguments.")?;
        let qualified=self.dom_text(args.get(1).ok_or("createElementNS requires two arguments.")?)?;
        script_attribute_names::validate_element_namespace_dom(namespace,qualified.view()).map_err(|(_,message)|message)?;
        if args.get(2).is_some_and(|v|!matches!(v,Value::Null|Value::Undefined)){return Err("Element creation options/custom registries are not implemented; no node was created.".into());}
        let namespace=if matches!(namespace,Value::Null|Value::Undefined){None}else{Some(self.dom_text(namespace)?)};
        let(tag,expanded_name,class)=element_names::prepare_dom(namespace,qualified)?;
        if owner==DOCUMENT&&class==Namespace::Html&&tag=="img"{return self.create_image_named(&[],expanded_name);}
        self.place_new_element(owner,tag,expanded_name,class)
    }

    fn place_new_element(&mut self,owner:u32,tag:String,expanded_name:Vec<ExpandedElementName>,class:Namespace)->Result<Value,String>{
        let node=Node{kind:NodeKind::Element{tag,expanded_name,id:None,href:None,attrs:Vec::new()},namespace:class,children:Vec::new()};
        // What the page parser keeps as plain data can be in the page tree, and
        // so can the style sheet of a drawing.
        let native=owner==DOCUMENT&&(class==Namespace::Html||crate::html::foreign_data(&node)||crate::html::resource_name(&node)=="style");
        if native{return self.create_dom_node_ns(node.kind,class);}
        self.append_inert_source_leaf(owner,None,node,0).map(Value::Host)
    }

    /// Whether `createElement` makes HTML elements, and whether it changes the
    /// case of their names. https://dom.spec.whatwg.org/#dom-document-createelement
    fn creates_html(&self,owner:u32)->(bool,bool){
        let kind=self.inert_document_kind_for_node(owner).unwrap_or(self.doc.kind);
        let xhtml=if owner==DOCUMENT{self.doc.content_type=="application/xhtml+xml"}else{matches!(self.state.inert_documents.node(owner).map(|node|&node.kind),Some(Kind::Document(doc)) if doc.content_type=="application/xhtml+xml")};
        (kind==DocumentKind::Html||xhtml,kind==DocumentKind::Html)
    }

    /// Whether `createElement` keeps the case of names.
    pub(in crate::scripting) fn creates_exact_names(&self,owner:u32)->bool{!self.creates_html(owner).1}

    pub(in crate::scripting) fn create_raw_local_element(&mut self,owner:u32,args:&[Value])->Result<Value,String>{let value=args.first().ok_or("createElement requires a local name.")?;if !script_attribute_names::valid_element_local_name_dom(script_attribute_names::converted_name(value).map_err(|(_,s)|s)?){return Err("Invalid element local name.".into());}if args.get(1).is_some_and(|v|!matches!(v,Value::Null|Value::Undefined)){return Err("Element creation options are not implemented; no node was created.".into());}let mut local=self.dom_text(value)?;let(html,fold)=self.creates_html(owner);if fold{local.make_ascii_lowercase();}if owner==DOCUMENT&&html&&local=="img"{return self.create_image(&[]);}let(tag,expanded_name,class)=if html{element_names::prepare_html_local(local)?}else{element_names::prepare_local(None,local)?};self.place_new_element(owner,tag,expanded_name,class)}
    pub(in crate::scripting) fn element_name_get(&mut self,node:usize,property:&str)->Result<Value,String>{
        if self.doc.nodes[node].namespace==Namespace::UnknownForeign{return Err(self.element_naming_error(node));}
        let NodeKind::Element{tag,expanded_name,..}=&self.doc.nodes[node].kind else{return Err("Native element names require an Element.".into());};
        let class=self.doc.nodes[node].namespace;let bytes=result_bytes(class,tag,expanded_name,property)?;
        if bytes>self.state.limits.host.string_bytes{return Err("Native element name exceeds the host string allowance.".into());}
        self.state.work(bytes)?;self.state.copies(bytes)?;
        copy_value(class,tag,expanded_name,property,self.doc.kind)
    }
    /// The namespace, the tag and the names of an element of any document.
    pub(super) fn element_name_parts(&self,object:u32)->Result<(Namespace,&str,&[ExpandedElementName]),String>{
        if self.state.inert_documents.node(object).is_some(){return self.inert_name_parts(object);}
        let node=node_index(object).and_then(|node|self.doc.nodes.get(node)).ok_or("Missing native named element.")?;
        let NodeKind::Element{tag,expanded_name,..}=&node.kind else{return Err("Native names require an Element.".into());};
        Ok((node.namespace,tag,expanded_name))
    }
    fn inert_name_parts(&self,object:u32)->Result<(Namespace,&str,&[ExpandedElementName]),String>{
        let node=self.state.inert_documents.node(object).ok_or("Missing native named element.")?;
        match &node.kind {
            Kind::Element(tag)=>Ok((Namespace::Html,tag,&[])),
            Kind::Parsed{source,..}=>{
                let source=self.parsed_source(*source).ok_or("Missing native named source.")?.0;
                let NodeKind::Element{tag,expanded_name,..}=&source.kind else{return Err("Native names require an Element.".into());};
                Ok((source.namespace,tag,expanded_name))
            },
            _=>Err("Native names require an Element.".into()),
        }
    }
    pub(in crate::scripting) fn inert_element_name_get(&mut self,object:u32,property:&str)->Result<Value,String>{
        let owner=self.state.inert_documents.node(object).ok_or("Missing element owner.")?.owner;
        let kind=if owner==DOCUMENT{self.doc.kind}else{match self.state.inert_documents.node(owner).map(|node|&node.kind){Some(Kind::Document(doc))=>doc.kind,Some(Kind::TemplateDocument{kind,..})=>*kind,_=>DocumentKind::Html}};
        let(class,tag,names)=self.inert_name_parts(object)?;let bytes=result_bytes(class,tag,names,property)?;
        if bytes>self.state.limits.host.string_bytes{return Err("Native element name exceeds the host string allowance.".into());}
        self.state.work(bytes)?;self.state.copies(bytes)?;
        let(class,tag,names)=self.inert_name_parts(object)?;copy_value(class,tag,names,property,kind)
    }
}

fn namespace_matches(namespace:NamespaceRef<'_>,query:&Value)->bool{
    let empty=matches!(query,Value::Null|Value::Undefined)||matches!(query,Value::String(s) if s.is_empty())||matches!(query,Value::StringUnits(s) if s.is_empty());
    match namespace {
        NamespaceRef::Null=>empty,
        NamespaceRef::Static(uri)=>match query{Value::String(s)=>s==uri,Value::StringUnits(s)=>s.iter().copied().eq(uri.encode_utf16()),_=>false},
        NamespaceRef::Owned(uri) if uri.logical_bytes()==0=>empty,
        NamespaceRef::Owned(uri)=>match query{Value::String(s)=>uri.code_units().eq(s.encode_utf16()),Value::StringUnits(s)=>uri.code_units().eq(s.iter().copied()),_=>false},
    }
}
fn namespace_bytes(namespace:NamespaceRef<'_>)->usize{match namespace{NamespaceRef::Null=>0,NamespaceRef::Static(s)=>s.len(),NamespaceRef::Owned(s)=>s.logical_bytes()}}
impl Bridge<'_>{
    pub(super) fn namespace_parent_element(&self,object:u32)->Option<u32>{
        let parent=if let Some(node)=self.state.inert_documents.node(object){node.parent}else{let node=node_index(object)?;self.doc.nodes.parent(node).filter(|&p|p!=0).map(node_handle)}?;
        (self.inert_node_type(parent)==Some(1)||node_index(parent).is_some_and(|node|matches!(self.doc.nodes.get(node).map(|n|&n.kind),Some(NodeKind::Element{..})))).then_some(parent)
    }
    fn namespace_start(&self,object:u32)->Result<Option<u32>,String>{
        if self.attr_receiver(object){return Ok(self.state.attributes[script_attr::index(object).unwrap()].owner);}
        if object==DOCUMENT{return Ok(self.doc.nodes[0].children.iter().copied().find(|&node|matches!(self.doc.nodes[node].kind,NodeKind::Element{..})).map(node_handle));}
        if let Some(node)=self.state.inert_documents.node(object){return Ok(match &node.kind{Kind::Document(doc)=>doc.html,Kind::TemplateDocument{html,..}=>*html,Kind::Doctype(_)|Kind::Fragment{..}=>None,_=>if self.inert_node_type(object)==Some(1){Some(object)}else{self.namespace_parent_element(object)}});}
        let node=node_index(object).filter(|&node|self.dom_accessible(node)).ok_or("Namespace lookup requires a genuine accessible Node.")?;
        Ok(match self.doc.nodes[node].kind{NodeKind::Element{..}=>Some(object),NodeKind::DocumentType(_)|NodeKind::DocumentFragment=>None,_=>self.namespace_parent_element(object)})
    }
    pub(super) fn namespace_facts(&self,object:u32)->Result<(Namespace,&[ExpandedElementName],&[crate::html::Attribute]),String>{
        if self.state.inert_documents.node(object).is_some(){
            let(class,_,names)=self.inert_name_parts(object)?;let attrs=self.inert_element_attributes(object).ok_or("Missing namespace attribute source.")?;return Ok((class,names,attrs));
        }
        let node=node_index(object).filter(|&node|node<self.doc.nodes.len()).ok_or("Missing namespace Element.")?;
        let NodeKind::Element{expanded_name,attrs,..}=&self.doc.nodes[node].kind else{return Err("Namespace ancestry requires an Element.".into());};
        Ok((self.doc.nodes[node].namespace,expanded_name,attrs))
    }
    pub(in crate::scripting) fn native_is_default_namespace(&mut self,object:u32,args:&[Value])->Result<Value,String>{
        let query=args.first().ok_or("isDefaultNamespace requires one argument.")?;
        if !matches!(query,Value::String(_)|Value::StringUnits(_)|Value::Null|Value::Undefined){return Err("Namespace query must be a converted nullable DOMString.".into());}
        if let Some(result)=self.frame_default_namespace(object){return result.map(|uri|Value::Bool(namespace_matches(uri.map_or(NamespaceRef::Null,NamespaceRef::Static),query)));}
        self.state.rebuild(self.doc)?;
        if object==DOCUMENT{self.state.work(self.doc.nodes[0].children.len())?;}
        let mut current=self.namespace_start(object)?;
        let maximum=self.doc.nodes.len().checked_add(self.state.inert_documents.entries.len()).and_then(|n|n.checked_add(self.state.inert_documents.adopted.len())).and_then(|n|n.checked_add(1)).ok_or("Namespace ancestry bound overflow.")?;
        for _ in 0..maximum {
            let Some(element)=current else{return Ok(Value::Bool(namespace_matches(NamespaceRef::Null,query)));};
            self.state.work(1)?;
            if let Some(result)=self.frame_default_namespace(element){return result.map(|uri|Value::Bool(namespace_matches(uri.map_or(NamespaceRef::Null,NamespaceRef::Static),query)));}
            let(class,names,attrs)=self.namespace_facts(element)?;
            let bytes=namespace_bytes(element_names::namespace(class,names)?).saturating_add(attrs.iter().fold(attrs.len(),|n,a|n.saturating_add(a.name.bytes()).saturating_add(a.value.logical_bytes()))).saturating_add(query.bytes());
            self.state.work(bytes)?;
            let(class,names,attrs)=self.namespace_facts(element)?;
            let namespace=element_names::namespace(class,names)?;
            if element_names::prefix(class,names)?.is_none()&&!matches!(namespace,NamespaceRef::Null){return Ok(Value::Bool(namespace_matches(namespace,query)));}
            if let Some(declaration)=attrs.iter().find(|attr|attr.name.namespace_uri().is_some_and(|uri|uri=="http://www.w3.org/2000/xmlns/")&&attr.name.prefix().is_none()&&attr.name.local()=="xmlns"){
                return Ok(Value::Bool(namespace_matches(NamespaceRef::Owned(&declaration.value),query)));
            }
            current=self.namespace_parent_element(element);
        }
        Err("Cyclic namespace ancestry.".into())
    }
}

#[derive(Clone,Copy)]
enum NamespaceResult{Null,Static(&'static str),Uri(u32),Prefix(u32),AttributeValue(u32,usize),AttributeLocal(u32,usize)}
impl Bridge<'_>{
 fn namespace_result_view(&self,result:NamespaceResult)->Result<Option<crate::dom_string::DomStringRef<'_>>,String>{
  use crate::dom_string::DomStringRef;
  Ok(match result{
   NamespaceResult::Null=>None,NamespaceResult::Static(value)=>Some(DomStringRef::Scalar(value)),
   NamespaceResult::Uri(element)=>{let(class,names,_)=self.namespace_facts(element)?;match element_names::namespace(class,names)?{NamespaceRef::Null=>None,NamespaceRef::Static(value)=>Some(DomStringRef::Scalar(value)),NamespaceRef::Owned(value)=>Some(value.view())}},
   NamespaceResult::Prefix(element)=>{let(class,names,_)=self.namespace_facts(element)?;element_names::prefix(class,names)?.map(DomString::view)},
   NamespaceResult::AttributeValue(element,index)=>Some(self.namespace_facts(element)?.2.get(index).ok_or("Namespace declaration changed during native lookup.")?.value.view()),
   NamespaceResult::AttributeLocal(element,index)=>Some(self.namespace_facts(element)?.2.get(index).ok_or("Namespace declaration changed during native lookup.")?.name.local().view()),
  })
 }
 fn namespace_result(&mut self,result:NamespaceResult)->Result<Value,String>{
  let Some(view)=self.namespace_result_view(result)?else{return Ok(Value::Null);};let length=view.logical_bytes();if length>self.state.limits.host.string_bytes{return Err("Namespace result exceeds the host string allowance.".into());}self.state.copies(length)?;
  let Some(view)=self.namespace_result_view(result)?else{unreachable!()};match view{crate::dom_string::DomStringRef::Scalar(value)=>Ok(Value::String(script_clone_node::copy_text(value)?)),crate::dom_string::DomStringRef::Raw(units)=>{let mut value=Vec::new();value.try_reserve_exact(units.len()).map_err(|_|"Cannot reserve namespace result units.")?;value.extend_from_slice(units);Ok(Value::StringUnits(value))}}
 }
 pub(in crate::scripting) fn native_namespace_lookup(&mut self,object:u32,args:&[Value],prefix_lookup:bool)->Result<Value,String>{
  let query=args.first().ok_or("Namespace lookup requires one argument.")?;if !matches!(query,Value::String(_)|Value::StringUnits(_)|Value::Null|Value::Undefined){return Err("Namespace lookup requires a converted nullable DOMString.".into());}
  let empty=namespace_matches(NamespaceRef::Null,query);
  if let Some(result)=self.frame_default_namespace(object){let namespace=result?;let result=if prefix_lookup||namespace.is_none(){NamespaceResult::Null}else if namespace_matches(NamespaceRef::Static("xml"),query){NamespaceResult::Static("http://www.w3.org/XML/1998/namespace")}else if namespace_matches(NamespaceRef::Static("xmlns"),query){NamespaceResult::Static("http://www.w3.org/2000/xmlns/")}else if empty{NamespaceResult::Static(namespace.unwrap())}else{NamespaceResult::Null};return self.namespace_result(result);}
  if prefix_lookup&&empty{return Ok(Value::Null);}
  self.state.rebuild(self.doc)?;if object==DOCUMENT{self.state.work(self.doc.nodes[0].children.len())?;}
  let mut current=self.namespace_start(object)?;let maximum=self.doc.nodes.len().checked_add(self.state.inert_documents.entries.len()).and_then(|n|n.checked_add(self.state.inert_documents.adopted.len())).and_then(|n|n.checked_add(1)).ok_or("Namespace lookup ancestry overflow.")?;
  for _ in 0..maximum{
   let Some(element)=current else{return Ok(Value::Null);};self.state.work(1)?;
   let(class,names,attrs)=self.namespace_facts(element)?;let bytes=namespace_bytes(element_names::namespace(class,names)?).checked_add(element_names::prefix(class,names)?.map_or(0,DomString::logical_bytes)).and_then(|n|attrs.iter().try_fold(n,|n,a|n.checked_add(a.name.bytes()).and_then(|n|n.checked_add(a.value.logical_bytes())))).and_then(|n|n.checked_add(query.bytes())).ok_or("Namespace lookup work overflow.")?;self.state.work(bytes)?;
   let(class,names,attrs)=self.namespace_facts(element)?;let namespace=element_names::namespace(class,names)?;let prefix=element_names::prefix(class,names)?;
   let result=if prefix_lookup{
    if namespace_matches(namespace,query)&&prefix.is_some(){Some(NamespaceResult::Prefix(element))}else{attrs.iter().enumerate().find(|(_,a)|a.name.prefix().is_some_and(|p|p=="xmlns")&&namespace_matches(NamespaceRef::Owned(&a.value),query)).map(|(index,_)|NamespaceResult::AttributeLocal(element,index))}
   }else if namespace_matches(NamespaceRef::Static("xml"),query){Some(NamespaceResult::Static("http://www.w3.org/XML/1998/namespace"))}else if namespace_matches(NamespaceRef::Static("xmlns"),query){Some(NamespaceResult::Static("http://www.w3.org/2000/xmlns/"))}else if !matches!(namespace,NamespaceRef::Null)&&prefix.map_or(empty,|p|namespace_matches(NamespaceRef::Owned(p),query)){Some(NamespaceResult::Uri(element))}else{
    attrs.iter().enumerate().find(|(_,a)|a.name.namespace_uri().is_some_and(|uri|uri=="http://www.w3.org/2000/xmlns/")&&(if empty{a.name.prefix().is_none()&&a.name.local()=="xmlns"}else{a.name.prefix().is_some_and(|p|p=="xmlns")&&namespace_matches(NamespaceRef::Owned(a.name.local()),query)})).map(|(index,a)|if a.value.logical_bytes()==0{NamespaceResult::Null}else{NamespaceResult::AttributeValue(element,index)})
   };
   if let Some(result)=result{return self.namespace_result(result);}current=self.namespace_parent_element(element);
  }Err("Cyclic namespace lookup ancestry.".into())
 }
}

#[cfg(test)]
#[path="script_node_namespace_lookup_storage_tests.rs"]
mod lookup_storage_tests;
