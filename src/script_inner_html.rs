//! A checked HTML fragment slice. Replacement stages every node/resource plan
//! before publishing children; old arena nodes and their native identities live
//! until document teardown. Unsupported contexts never commit a parsed prefix.
use super::*;
use output::RequestMarkup;

#[path = "script_markup_output.rs"]
mod output;
pub(super) use output::Markup;
pub(super) const REQUEST_TEMPLATE_UNAVAILABLE: &str =
    "HTML request serialization of template contents is unavailable.";
pub(super) const REQUEST_SVG_UNAVAILABLE: &str =
    "HTML request serialization of inline SVG or MathML is unavailable.";

pub(super) fn raw_text(name: &str, scripting: bool) -> bool {
    matches!(name, "script" | "style" | "xmp" | "iframe" | "noembed" | "noframes" | "plaintext") || name == "noscript" && scripting
}

pub(super) fn serializes_as_void(name: &str) -> bool {
    crate::html::is_void(name) || matches!(name, "basefont" | "bgsound" | "frame" | "keygen")
}

impl Bridge<'_> {
    /// Whether an element has markup to read and to set.
    pub(super) fn markup_receiver(&self, object: u32) -> bool {
        self.attr_element_receiver(object) || self.template_receiver(object) || self.inert_node_type(object) == Some(1)
    }

    /// The markup of an element, in the language of its document.
    /// https://html.spec.whatwg.org/multipage/dynamic-markup-insertion.html#fragment-serializing-algorithm-steps
    pub(super) fn element_markup(&mut self, object: u32, include_element: bool) -> Result<Value, String> {
        use script_inert_documents::xml_markup::Part;
        if self.xml_markup(object) {
            return self.serialize_xml(object, if include_element { Part::WellFormed } else { Part::WellFormedContent });
        }
        match node_index(object).filter(|_| self.inert_node_type(object).is_none()) {
            Some(node) => self.serialize_html(node, include_element),
            None => self.serialize_inert_html(object, include_element),
        }
    }

    /// What a script sets as the content of an element of the page in XML.
    pub(super) fn parse_page_xml(&mut self, node: usize, source: crate::dom_string::DomStringRef<'_>) -> Result<Document, String> {
        let parsed = self.parse_xml_fragment(Some(node_handle(node)), source)?;
        if self.owned_native_textarea(node) || self.title_receiver(node_handle(node)) {
            let available = self.state.retained_limit.saturating_sub(self.state.retained);
            self.validate_native_rcdata_output(&parsed, available, tag(self.doc, node))?;
        }
        Ok(parsed)
    }

    // https://html.spec.whatwg.org/multipage/dynamic-markup-insertion.html#dom-element-outerhtml
    pub(super) fn serialize_html(&mut self, node: usize, include_element: bool) -> Result<Value, String> {
        let mut markup = Markup::new();
        self.serialize_html_into(node, include_element, &mut markup)?;
        markup.finish(self.state)
    }

    pub(super) fn serialize_html_request(&mut self, room: usize) -> Result<Vec<u8>, String> {
        let room = room.min(self.state.limits.host.string_bytes)
            .min(self.state.retained_limit.saturating_sub(self.state.retained));
        let mut markup = Markup::Request(RequestMarkup::measure(room));
        self.serialize_html_into(0, false, &mut markup)?;
        let Markup::Request(measured) = markup else { unreachable!() };
        let length = measured.measured()?;
        self.state.copies(length)?;
        output::poll(self.state)?;
        let mut markup = Markup::Request(RequestMarkup::write(length, room)?);
        self.serialize_html_into(0, false, &mut markup)?;
        let Markup::Request(written) = markup else { unreachable!() };
        output::poll(self.state)?;
        written.finish()
    }

    fn serialize_html_into(&mut self, node: usize, include_element: bool, out: &mut Markup) -> Result<(), String> {
        // The synthetic Document root has no element namespace.
        let html = self.doc.nodes[node].namespace == crate::html::Namespace::Html
            || node == 0 && !include_element && self.doc.kind == crate::html::DocumentKind::Html;
        if !html&&!matches!(self.doc.nodes[node].namespace,crate::html::Namespace::Svg|crate::html::Namespace::Other){return Err("HTML serialization requires known namespace provenance.".into());}
        if !include_element && html && tag(self.doc, node) == "template" {
            return self.template_html_into(node_handle(node), out);
        }
        if !include_element && html && serializes_as_void(tag(self.doc, node)) { return Ok(()); }
        enum Visit {
            Node(usize, bool, bool),
            Children { node: usize, next: usize, raw: bool },
        }
        let mut stack = Vec::new();
        stack.try_reserve(1).map_err(|_| "Cannot reserve HTML traversal.")?;
        if include_element {
            stack.push(Visit::Node(node, false, false));
        } else {
            let raw = html && raw_text(tag(self.doc, node), self.doc.scripting_enabled);
            stack.push(Visit::Children { node, next: 0, raw });
        }
        while let Some(visit) = stack.pop() {
            self.state.work(1)?;
            let (node, end, raw) = match visit {
                Visit::Node(node, end, raw) => (node, end, raw),
                Visit::Children { node, next, raw } => {
                    if let Some(&child) = self.doc.nodes[node].children.get(next) {
                        stack.try_reserve(2).map_err(|_| "Cannot reserve HTML traversal.")?;
                        stack.push(Visit::Children { node, next: next + 1, raw });
                        stack.push(Visit::Node(child, false, raw));
                    }
                    continue;
                }
            };
            if matches!(self.doc.nodes[node].namespace, crate::html::Namespace::Svg | crate::html::Namespace::Other)
                && matches!(out, Markup::Request(_)) {
                return Err(REQUEST_SVG_UNAVAILABLE.into());
            }
            let item = &self.doc.nodes[node];
            match &item.kind {
                NodeKind::DocumentType(data)=>{out.wrapped(self.state, "<!DOCTYPE ", &data.name, ">")?;},
                NodeKind::DocumentFragment => {
                    stack.push(Visit::Children { node, next: 0, raw });
                }
                NodeKind::Text(text) | NodeKind::Cdata(text) => out.escaped(self.state, text.view(), false, raw)?,
                NodeKind::Comment(data) => {
                    out.wrapped(self.state, "<!--", data, "-->")?;
                }
                NodeKind::ProcessingInstruction { target, data } => out.processing_instruction(self.state, target, data)?,
                NodeKind::Element { tag, attrs, expanded_name, .. } => {
                    if !matches!(item.namespace,crate::html::Namespace::Html|crate::html::Namespace::Svg|crate::html::Namespace::Other) { return Err("HTML serialization of unsupported foreign content is not implemented.".into()); }
                    let local = crate::html::element_names::local(item.namespace, tag, expanded_name)?;
                    if end { out.close_tag(self.state, local)?; continue; }
                    out.open_tag(self.state, local, attrs)?;
                    if item.namespace==crate::html::Namespace::Html && tag=="template" {
                        if matches!(out, Markup::Request(_)) {
                            return Err(REQUEST_TEMPLATE_UNAVAILABLE.into());
                        }
                        // Contents belong to the appropriate inert owner, not
                        // the loaded source's hidden children. Share total output.
                        self.template_html_into(node_handle(node), out)?;
                        out.close_tag(self.state, crate::dom_string::DomStringRef::Scalar("template"))?;
                        continue;
                    }
                    if item.namespace!=crate::html::Namespace::Html || !serializes_as_void(tag) {
                        stack.try_reserve(2).map_err(|_| "Cannot reserve HTML traversal.")?;
                        stack.push(Visit::Node(node, true, false));
                        let raw = item.namespace==crate::html::Namespace::Html && raw_text(tag, self.doc.scripting_enabled);
                        stack.push(Visit::Children { node, next: 0, raw });
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn set_inner_html(&mut self,node:usize,source:&str)->Result<(),String>{
        self.set_inner_html_source(node,crate::dom_string::DomStringRef::Scalar(source))
    }

    pub(super) fn set_inner_html_units(&mut self,node:usize,source:&[u16])->Result<(),String>{
        self.set_inner_html_source(node,crate::dom_string::DomStringRef::Raw(source))
    }

    // Source NULL can expand after source admission. Observation and commit
    // validate authoritative decoded Text independently of retained backing.
    pub(super) fn validate_inner_html_text(&mut self,parsed:&Document)->Result<(),String>{
        self.state.work(parsed.nodes.len())?;
        for node in parsed.nodes.iter().skip(1){
            if matches!(&node.kind,NodeKind::Text(text) if text.logical_bytes()>self.state.limits.host.string_bytes){
                return Err("Decoded HTML Text exceeds the host string limit.".into());
            }
        }
        Ok(())
    }

    /// The parser context for markup that an element of the page receives.
    pub(super) fn html_fragment_context(&mut self,node:usize)->Result<crate::html::FragmentContext<'_>,String>{
        let mut in_form=false;
        let mut ancestor=Some(node);
        while let Some(at)=ancestor{
            self.state.work(1)?;
            if crate::html::html_name(&self.doc.nodes[at])=="form"{in_form=true;break;}
            ancestor=self.doc.nodes.parent(at);
        }
        Ok(crate::html::FragmentContext{name:tag(self.doc,node),namespace:self.doc.nodes[node].namespace,encoding:self.doc.attr(node,"encoding"),mode:self.doc.mode,in_form})
    }

    // Observation and native commit must predict the same actual parsed tree.
    pub(super) fn parse_inner_html_units(&mut self,node:usize,units:&[u16])->Result<Document,String>{
        // Other contexts retain their existing native lifecycle guards.
        // No lossy projection supplies source or markup authority.
        if !self.doc.scripting_enabled||!self.movable_noscript_host(node)?{return Err("Exact UTF-16 innerHTML outside passive NOSCRIPT contexts is not implemented.".into());}
        let logical=units.len().checked_mul(2).ok_or("HTML literal source size overflow.")?;
        if logical>self.state.limits.host.string_bytes{return Err("HTML literal source exceeds the host string limit.".into());}
        let scratch=units.len().checked_mul(7).ok_or("HTML literal temporary size overflow.")?;
        self.state.work(scratch)?;self.state.copies(scratch)?;
        let available=self.state.retained_limit.saturating_sub(self.state.retained);
        if scratch>available{return Err("HTML literal temporary storage allowance exhausted.".into());}
        crate::html::parse_contextual_fragment_units(units,tag(self.doc,node),self.doc.scripting_enabled,available)
    }

    // Observation and native replacement share the real RCDATA parser.
    // Existing text transactions own native defaults/Reset and displayed title.
    pub(super) fn parse_native_rcdata_inner_html(&mut self,node:usize,source:&str)->Result<Document,String>{
        if !self.takes_markup_as_text(node){return Err("Text markup requires a TITLE, TEXTAREA, STYLE or SCRIPT element.".into());}
        if source.len()>self.state.limits.host.string_bytes{return Err("HTML fragment source exceeds the host string limit.".into());}
        let scratch=source.len().checked_mul(7).ok_or("Native RCDATA markup temporary size overflow.")?;
        self.state.work(scratch)?;self.state.copies(scratch)?;
        let available=self.state.retained_limit.saturating_sub(self.state.retained);
        if scratch>available{return Err("Native RCDATA markup temporary storage allowance exhausted.".into());}
        let context=tag(self.doc,node);
        let parsed=crate::html::parse_fragment(source,context,self.doc.scripting_enabled)?;
        self.validate_native_rcdata_output(&parsed,available,context)?;
        Ok(parsed)
    }

    fn validate_native_rcdata_output(&self,parsed:&Document,available:usize,context:&str)->Result<(),String>{
        if parsed.nodes[0].children.len()>1||parsed.nodes.len()>2
            ||parsed.nodes.iter().skip(1).any(|node|!matches!(node.kind,NodeKind::Text(_))||!node.children.is_empty()){
            return Err("Native RCDATA did not produce a single native Text.".into());
        }
        // Literal NULL expands to U+FFFD. Source admission does not establish
        // decoded DOMString admission, even in a text-only tokenizer state.
        if parsed.nodes.iter().skip(1).any(|node|matches!(&node.kind,NodeKind::Text(text) if text.logical_bytes()>self.state.limits.host.string_bytes)){
            return Err(format!("Decoded {context} output exceeds the host string limit."));
        }
        if parsed.nodes.iter().skip(1).any(|node|node_bytes(node)>available){return Err("Native RCDATA decoded output exceeds its storage allowance.".into());}
        Ok(())
    }

    pub(super) fn parse_title_inner_html_units(&mut self,node:usize,units:&[u16])->Result<Document,String>{
        if self.owned_native_textarea(node)||!self.takes_markup_as_text(node){return Err("Exact text markup requires a TITLE, STYLE or SCRIPT element.".into());}
        let logical=units.len().checked_mul(2).ok_or("TITLE markup source size overflow.")?;
        if logical>self.state.limits.host.string_bytes{return Err("TITLE markup source exceeds the host string limit.".into());}
        let scratch=units.len().checked_mul(12).ok_or("TITLE markup temporary size overflow.")?;
        self.state.work(scratch)?;self.state.copies(scratch)?;
        let available=self.state.retained_limit.saturating_sub(self.state.retained);
        if scratch>available{return Err("TITLE markup temporary storage allowance exhausted.".into());}
        let parsed=crate::html::parse_contextual_fragment_units(units,tag(self.doc,node),self.doc.scripting_enabled,available)?;
        self.validate_native_rcdata_output(&parsed,available,tag(self.doc,node))?;
        Ok(parsed)
    }

    fn set_inner_html_source(&mut self,node:usize,source:crate::dom_string::DomStringRef<'_>)->Result<(),String>{
        self.state.rebuild(self.doc)?;
        if !matches!(self.doc.nodes[node].namespace, crate::html::Namespace::Html | crate::html::Namespace::Svg) && !crate::html::is_mathml(&self.doc.nodes[node]) {
            return Err("innerHTML replacement requires an HTML, SVG or MathML element.".into());
        }
        let mut xml=if self.doc.kind==crate::html::DocumentKind::Xml{Some(self.parse_page_xml(node,source)?)}else{None};
        if self.takes_markup_as_text(node){
            let parsed=if let Some(parsed)=xml.take(){parsed}else{match source{
                crate::dom_string::DomStringRef::Scalar(source)=>self.parse_native_rcdata_inner_html(node,source)?,
                crate::dom_string::DomStringRef::Raw(units)=>{
                    if self.owned_native_textarea(node){return Err("Native textarea defaults cannot represent unpaired UTF-16 units.".into());}
                    self.parse_title_inner_html_units(node,units)?
                },
            }};
            let text=if parsed.nodes.len()==1{DomString::new()}else{
                let NodeKind::Text(text)=parsed.nodes.into_iter().next_back().unwrap().kind else{unreachable!("RCDATA Text checked above")};text
            };
            return self.set_text_content(node,text);
        }
        let passive_noscript = self.doc.scripting_enabled && self.movable_noscript_host(node)?;
        if passive_noscript {
            if let Some(parent) = self.doc.nodes.parent(node) { self.mutation_ancestors(parent)?; }
        } else {
            self.mutation_ancestors(node)?;
        }
        let staged=if let Some(staged)=xml{staged}else{match source{
            crate::dom_string::DomStringRef::Scalar(source)=>{
                self.state.work(source.len())?;
                self.state.copies(source.len().saturating_mul(2))?;
                if source.len()>self.state.limits.host.string_bytes{return Err("HTML fragment source exceeds the host string limit.".into());}
                let scripting=self.doc.scripting_enabled;
                let context=self.html_fragment_context(node)?;
                crate::html::parse_contextual_fragment(source,context,scripting)?
            },
            crate::dom_string::DomStringRef::Raw(units)=>{
                self.parse_inner_html_units(node,units)?
            },
        }};
        self.validate_inner_html_text(&staged)?;
        if self.text_resource(node) && staged.nodes.iter().skip(1).any(|node| matches!(node.kind, NodeKind::Element { .. })) {
            return Err("An element inside of a style or script element is not implemented; no tree was changed.".into());
        }
        let count = staged.nodes.len() - 1;
        self.check_node_limit(count)?;
        let base = self.doc.nodes.len();
        let connected = self.doc.nodes.connected(node);
        let mut old = Vec::new();
        for child in self.doc.nodes[node].children.clone() {
            old.extend(self.leaving_subtree(child)?);
        }
        let sheets = self.prepare_style_transfers(&[], &old, connected)?;
        let mut bytes = 0usize;
        let mut scripts = Vec::new();
        let mut images = Vec::new();
        let mut undecided = Vec::new();
        let mut styles = Vec::new();
        let mut parked = Vec::new();
        if !connected && (1..staged.nodes.len()).any(|at| staged.parked_template(at)) {
            parked.try_reserve_exact(count).map_err(|_| "Cannot reserve template membership.")?;
            for local in 1..staged.nodes.len() {
                let mut inside = false;
                for at in staged.nodes.ancestors(local).skip(1) {
                    self.state.work(1)?;
                    if staged.parked_template(at) { inside = true; break; }
                }
                parked.push(inside);
            }
        }
        for local in 0..staged.nodes.len() {
            self.state.work(1 + staged.nodes[local].children.len())?;
            if local == 0 { continue; }
            let item = &staged.nodes[local];
            bytes = bytes.checked_add(node_bytes(item)).ok_or("HTML fragment retained size overflow.")?;
            bytes = bytes.checked_add(child_link_bytes(&item.children)).ok_or("HTML fragment child storage overflow.")?;
            self.state.copies(item.children.len().checked_mul(size_of::<usize>()).ok_or("HTML fragment child copy work overflow.")?)?;
            if let NodeKind::Element { tag: name, attrs, .. } = &item.kind {
                let href = match &item.kind { NodeKind::Element {href, ..} => href.as_ref().map_or(0, String::len), _ => 0 };
                bytes = bytes.checked_add(name.len()).and_then(|bytes| bytes.checked_add(href)).ok_or("HTML fragment retained size overflow.")?;
                let foreign = svg_dom::foreign_data(item);
                let style = crate::html::resource_name(item) == "style";
                if item.namespace != crate::html::Namespace::Html && !foreign && !style
                    || forms::kind(&staged, local).is_some() && name != "select" && name != "button" && !forms::fragment_text_input(&staged, local) && !forms::fragment_checkbox_input(&staged, local) && forms::textarea_content(&staged, local).is_none()
                    || name == "link" && !script_stylesheets::bare_fragment_link(&staged, local)
                    || name == "template" && (connected || self.doc.kind != crate::html::DocumentKind::Html
                        || staged.nodes.ancestors(local).any(|at| crate::html::html_name(&staged.nodes[at]) == "form"))
                    || matches!(name.as_str(), "meta" | "iframe" | "audio" | "video") {
                    return Err("HTML fragment replacement of native controls/forms or unsupported resources is not implemented.".into());
                }
                if (style || matches!(name.as_str(), "script" | "img" | "input" | "button" | "select" | "textarea" | "link"))
                    && parked.get(local - 1) == Some(&true) {
                    return Err("Active resources and controls in template fragments are not supported.".into());
                }
                if style {
                    if styles.is_empty() { self.validate_style_destination(node)?; }
                    styles.push(base + local - 1);
                }
                self.state.work(attrs.len())?;
                if let Some(text) = forms::textarea_content(&staged, local) {
                    // Native admission collects and normalizes the RCDATA default
                    // before copying it into the editor. Charge temporary work
                    // here; the shared commit charges the retained control below.
                    self.state.work(text.len().saturating_mul(3))?;
                    self.state.copies(text.len().saturating_mul(2))?;
                }
                if let Some(style) = staged.attr(local, "style") { validate_style(style, self.state.limits.host.string_bytes)?; }
                if name == "script" { scripts.push(base + local - 1); }
                if name == "img" {
                    if !connected {
                        if staged.attr(local, "src").is_some() || staged.attr(local, "srcset").is_some() { undecided.push(base + local - 1); }
                    } else if staged.attr(local, "srcset").is_some_and(crate::image_selection::has_srcset_tokens)
                        || staged.nodes.parent(local).is_some_and(|parent| matches!(&staged.nodes[parent].kind, NodeKind::Element { tag, .. } if tag == "picture")
                            || parent == 0 && tag(self.doc, node) == "picture") {
                        undecided.push(base + local - 1);
                    } else {
                        images.push((base + local - 1, staged.attr(local, "src").map(str::to_owned),
                            crate::http::image_request::ImageMarks {
                                priority: crate::http::image_request::Priority::of(&staged, local),
                                ..crate::http::image_request::ImageMarks::new(staged.attr(local, "crossorigin"),
                                    staged.attr(local, "referrerpolicy"), self.doc.referrer_policy())
                            }));
                    }
                }
            }
        }
        self.state.copies(bytes)?;
        self.reserve_image_changes(images.len(), images.iter().filter(|(_, source, _)| source.is_some()).count())?;
        self.reserve_undecided(undecided.len())?;
        let mut image_plans = Vec::new();
        image_plans.try_reserve(images.len()).map_err(|_| "HTML image-plan reservation failed.")?;
        for (image, source, marks) in images {
            image_plans.push((image, self.prepare_image_change(image, source.as_deref(), 1.0, marks)?));
        }
        self.doc.nonce_unsafe_nodes.try_reserve(staged.nonce_unsafe_nodes.len()).map_err(|_| "HTML nonce metadata reservation failed.")?;
        let mut children = Vec::new();
        self.state.copies(staged.nodes[0].children.len().checked_mul(size_of::<usize>()).ok_or("HTML root child copy work overflow.")?)?;
        children.try_reserve_exact(staged.nodes[0].children.len()).map_err(|_| "HTML children reservation failed.")?;
        children.extend(staged.nodes[0].children.iter().map(|&child| base + child - 1));
        let mut form_roots = Vec::new();
        form_roots.try_reserve(self.doc.nodes[node].children.len().saturating_add(children.len())).map_err(|_| "Select fragment roots reservation failed.")?;
        form_roots.extend(self.doc.nodes[node].children.iter().map(|&root| (root, None)));
        form_roots.extend(children.iter().map(|&root| (root, Some(node))));
        let form_plan = self.prepare_select_form_change(Some((&staged, base)), &form_roots)?;
        self.state.copies(form_plan.retained_bytes)?;
        let bytes = bytes.checked_add(form_plan.retained_bytes).and_then(|bytes|bytes.checked_add(child_link_bytes(&children)))
            .ok_or("HTML/native select payload overflow.")?;
        // Detached old nodes and their own buffers stay retained; only this
        // replaced root vector is dropped. Child record copies were prepaid.
        let released = child_link_bytes(&self.doc.nodes[node].children);
        let available = self.state.retained.checked_sub(released)
            .and_then(|retained|self.state.retained_limit.checked_sub(retained))
            .and_then(|available|available.checked_sub(bytes)).ok_or("HTML node/payload backing allowance exhausted.")?;
        let (node_growth, node_bytes) = self.prepare_main_nodes(count, available)?;
        self.state.prepare_range_changes(1,old.len())?;
        let followers = self.prepare_followers(&forms::ContentChange { nodes: &old, leaving: old.len(), parent: Some(node), staged: Some(&staged), ..Default::default() })?;
        if connected { self.reserve_style_updates(styles.len())?; } else { styles.clear(); }
        self.state.replace_storage(released, bytes.checked_add(node_bytes).ok_or("HTML node/payload storage overflow.")?, bytes)?;
        self.state.ranges_remove(node,0,self.doc.nodes[node].children.len(),&old);
        self.commit_main_nodes(node_growth);
        // No fallible operation follows publication of the new child list.
        for &old in &old { self.state.detached_nodes.insert(old); }
        self.add_empty_main_nodes(count);
        self.doc.nodes.replace_children(node, children);
        for (offset, mut item) in staged.nodes.into_iter().skip(1).enumerate() {
            let id = base + offset;
            for child in &mut item.children { *child += base - 1; }
            self.doc.nodes.swap_record(id, &mut item);
            if parked.get(offset) == Some(&true) { continue; }
            self.state.dom.created.insert(id);
            if !connected { self.state.detached_nodes.insert(id); } else { self.state.note_autofocus(self.doc, id); }
        }
        self.state.dom.fragment_scripts.extend(scripts);
        self.doc.nonce_unsafe_nodes.extend(staged.nonce_unsafe_nodes.into_iter().map(|local| base + local - 1));
        form_plan.commit(self.forms);
        self.commit_inline_sheet_batch(sheets);
        self.commit_departure(&old);
        self.commit_followers(followers, &old);
        // The policy and the limits apply to each new sheet.
        self.commit_style_updates(styles);
        self.commit_image_connections(script_images::ImageConnections { plans: image_plans, undecided, entering: Vec::new() });
        self.state.dom_committed();
        self.state.dirty = true;
        if connected { self.state.layout_changed(); }
        self.settle_form_owners(base..base + count)?;
        self.copied_handlers(base..base + count, false);
        Ok(())
    }
}

#[cfg(test)]
#[path = "script_inner_html_tests.rs"]
mod tests;

#[cfg(test)]
mod noscript_fragment_context_tests {
 use super::*;
 #[test]
 fn checked_svg_space_fragment_transfers() {
  let (mut doc,mut forms,mut page)=fixture();
  run(&mut doc,&mut forms,&mut page,r#"var root=document.getElementById('root'),old=root.firstChild;root.innerHTML='<svg id=icon xml:space="preserve"><path d="M0 0H1V1Z"/></svg>';var icon=document.getElementById('icon');if(!icon||root.firstChild!==icon||icon.getAttribute('xml:space')!=='preserve'||old.parentNode!==null)throw 'svg fragment transfer';"#);
 }
 fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse_loaded_document_with_scripting("<body><div id=root><b id=old>Old</b></div><p id=out>Real</p>",true,&||Ok(())).unwrap();let mut f=Forms::new(&d);let mut p=Page::new();let l=crate::navigation::address("https://fragment-noscript.test/",&crate::navigation::Location::home()).unwrap();p.set_location(&l);p.set_resource_base(&l);assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}
 fn run(d:&mut Document,f:&mut Forms,p:&mut Page,source:&str){p.runtime.execute(source,&mut Bridge{doc:d,forms:f,state:&mut p.state}).unwrap();}
 #[test]
 fn noscript_fragment_context_native_markup_observation_raw_reads_and_serialization(){
  let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"var root=document.getElementById('root'),old=root.firstChild,watch=new MutationObserver(function(){});watch.observe(root,{childList:true});var raw='<img id=fake src=missing><script>window.bad=1;</script><style>p{color:red}</style>&amp;';root.innerHTML='<noscript id=fallback>'+raw+'</noscript><p id=after>After</p>';var fallback=document.getElementById('fallback'),records=watch.takeRecords();if(!fallback||fallback.firstChild.nodeType!==3||fallback.firstChild.data!==raw||fallback.textContent!==raw||fallback.innerHTML!==raw||fallback.outerHTML!=='<noscript id="fallback">'+raw+'</noscript>'||document.querySelectorAll('noscript').length!==1||document.getElementById('fake')!==null||document.querySelectorAll('script').length||old.parentNode!==null||records.length!==1||records[0].target!==root||records[0].removedNodes[0]!==old||records[0].addedNodes.length!==2||records[0].addedNodes[0]!==fallback||records[0].addedNodes[1]!==document.getElementById('after')||window.bad!==undefined)throw 'native fragment data and real records';"#);
  assert!(p.take_dynamic_scripts().is_empty());assert!(p.take_dynamic_stylesheets().is_empty());assert!(!d.nodes.iter().any(|n|matches!(&n.kind,NodeKind::Element{tag,..}if tag=="img"||tag=="script"||tag=="style")));
 }
 #[test]
 fn noscript_fragment_context_native_resource_refusal_is_atomic_and_recovers(){
  let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"var root=document.getElementById('root'),old=root.firstChild,markup='<noscript id=fallback><img id=fake src=missing>&amp;</noscript>',watch=new MutationObserver(function(){});watch.observe(root,{childList:true});"#);p.state.rebuild(&d).unwrap();let before=format!("{:?}",d.nodes);let commits=p.state.dom_commits;let limit=p.state.retained_limit;
  for mode in 0..3{p.begin_job();match mode{0=>p.state.copy_work=0,1=>p.state.host_work=0,_=>p.state.retained_limit=p.state.retained};let error=p.runtime.execute("root.innerHTML=markup;",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();let category=error.to_ascii_lowercase();assert!(match mode{0=>category.contains("dom string work limit"),1=>category.contains("dom work limit"),_=>category.contains("storage")||category.contains("allowance")||category.contains("retained")},"{mode}: {error}");assert_eq!(format!("{:?}",d.nodes),before);assert_eq!(p.state.dom_commits,commits);p.state.retained_limit=limit;p.begin_job();run(&mut d,&mut f,&mut p,"if(root.firstChild!==old||watch.takeRecords().length||document.getElementById('fallback')!==null)throw 'atomic fragment refusal';");}
  p.begin_job();run(&mut d,&mut f,&mut p,"root.innerHTML=markup;var fallback=document.getElementById('fallback');if(old.parentNode!==null||fallback.firstChild.nodeType!==3||fallback.textContent!=='<img id=fake src=missing>&amp;'||document.getElementById('fake')!==null||watch.takeRecords().length!==1)throw 'fragment recovery';");assert!(p.take_dynamic_scripts().is_empty());assert!(p.take_dynamic_stylesheets().is_empty());
 }
}

#[cfg(test)]
#[path="script_noscript_inner_html_tests.rs"]
mod noscript_inner_html_tests;

#[cfg(test)]
#[path="script_noscript_inner_html_units_tests.rs"]
mod noscript_inner_html_units_tests;

#[cfg(test)]
#[path="script_textarea_inner_html_tests.rs"]
mod textarea_inner_html_tests;

#[cfg(test)]
#[path="script_title_inner_html_tests.rs"]
mod title_inner_html_tests;

#[cfg(test)]
#[path="script_inner_html_buttons_tests.rs"]
mod inner_html_buttons_tests;

#[cfg(test)]
#[path="script_inner_html_output_tests.rs"]
mod inner_html_output_tests;

#[cfg(test)]
#[path="script_svg_html_serialization_tests.rs"]
mod svg_html_serialization_tests;

#[cfg(test)]
#[path="script_template_html_serialization_tests.rs"]
mod template_html_serialization_tests;

#[cfg(test)]
#[path = "script_foreign_markup_tests.rs"]
mod foreign_markup_tests;
