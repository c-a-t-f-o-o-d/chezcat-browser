//! New fragment controls are prepared independently; existing editors/selections
//! are never reconstructed. Removed controls retain native identity and values.
use super::*;

#[derive(Default)]
pub(crate) struct SelectFormPlan {
    pub(crate) additions: BTreeMap<usize, Control>,
    pub(crate) metadata: Vec<(usize, Option<usize>, bool, usize)>,
    pub(crate) radio_checked: Vec<(usize, bool)>,
    pub(crate) retained_bytes: usize,
}
impl SelectFormPlan {
    pub(crate) fn commit(mut self, forms: &mut Forms) {
        // BTreeMap has no fallible reserve API. New entries were constructed in
        // the private plan; append/update has no recoverable Result or reentry.
        forms.controls.append(&mut self.additions);
        for (node, owner, disabled, root) in self.metadata {
            let control = forms.controls.get_mut(&node).expect("Prepared select control");
            control.owner = owner;
            control.disabled = disabled;
            control.group_root = root;
        }
        for (node, checked) in self.radio_checked {
            forms.controls.get_mut(&node).expect("Prepared radio group member").checked = checked;
        }
    }
}
fn select_bytes(control: &Control) -> usize {
    control.select.as_ref().map_or(0, |select| {
        select.options.iter().map(|option| option.value.len() + option.label.len()).sum::<usize>()
            + select.rows.iter().map(|row| match row { SelectRow::Group { label, .. } => label.len(), _ => 0 }).sum::<usize>()
    })
}

/// Single-line text-family states share the parsed INPUT classification.
pub(crate) fn fragment_text_input(doc: &Document, node: usize) -> bool {
    doc.nodes.get(node).is_some_and(|item| item.namespace == crate::html::Namespace::Html)
        && tag(doc, node) == "input"
        && input_kind(doc.attr(node,"type").unwrap_or("")) == Kind::Text
}

/// New checkbox admission is separate from the text and hidden INPUT families.
pub(crate) fn fragment_checkbox_input(doc: &Document, node: usize) -> bool {
    doc.nodes.get(node).is_some_and(|item|
        item.namespace == crate::html::Namespace::Html && item.children.is_empty())
        && tag(doc, node) == "input"
        && doc.attr(node, "type").is_some_and(|value| value.eq_ignore_ascii_case("checkbox"))
}

pub(crate) fn native_radio_input(doc: &Document, node: usize) -> bool {
    doc.nodes.get(node).is_some_and(|item|
        item.namespace == crate::html::Namespace::Html && item.children.is_empty())
        && tag(doc, node) == "input"
        && doc.attr(node, "type").is_some_and(|value| value.eq_ignore_ascii_case("radio"))
}

/// The HTML RCDATA tokenizer produces either no child or one plain Text
/// node. Only this shape can move as a unit with its existing native editor.
pub(crate) fn textarea_content(doc: &Document, node: usize) -> Option<&str> {
    let item = doc.nodes.get(node)?;
    if item.namespace != crate::html::Namespace::Html || tag(doc, node) != "textarea" { return None; }
    match item.children.as_slice() {
        [] => Some(""),
        [child] => {
            let child = doc.nodes.get(*child)?;
            match &child.kind {
                NodeKind::Text(text) | NodeKind::Cdata(text) if child.namespace == crate::html::Namespace::None && child.children.is_empty() => Some(text),
                _ => None,
            }
        }
        _ => None,
    }
}

pub(super) fn fragment_editor_control(doc: &Document, node: usize, kind: Kind, name: &str, initial: &str) -> Result<(Control, usize), String> {
    if name.len() > MAX_QUERY || initial.encode_utf16().count() > MAX_VALUE_UNITS {
        return Err("Native control name/value limit reached; no control was admitted.".into());
    }
    let mut value = Editor::default();
    if kind == Kind::Text { value = TextInputState::from_document(doc, node).editor(initial)?; }
    else { set_form_value(&mut value, initial, kind); }
    fragment_editor_control_with_value(doc, node, kind, name, initial.into(), value, false)
}

/// Shared native metadata assembly. A clone supplies its separately copied
/// live editor and dirty flag instead of deriving them from its new default.
pub(super) fn fragment_editor_control_with_value(doc: &Document, node: usize, kind: Kind,
    name: &str, initial: String, value: Editor, dirty_value: bool) -> Result<(Control, usize), String> {
    let caption = if matches!(kind, Kind::Checkbox | Kind::Radio) { String::new() } else { caption(doc, node, kind) };
    let retained = name.len().checked_add(initial.len()).and_then(|bytes| bytes.checked_add(caption.len()))
        .and_then(|bytes| bytes.checked_add(value.chars.len().checked_mul(std::mem::size_of::<char>())?))
        .ok_or("Native control retained payload overflow.")?;
    let checked = doc.attr(node, "checked").is_some();
    Ok((Control { owner: None, group_root: node, kind, value, password: kind == Kind::Text && doc.attr(node,"type").is_some_and(|value|value.eq_ignore_ascii_case("password")), text_state: TextInputState::from_document(doc, node), dirty_value, last_value_change_user: false,
        name: name.into(), caption, disabled: doc.attr(node, "disabled").is_some(),
        readonly: doc.attr(node, "readonly").is_some(), required: doc.attr(node, "required").is_some(), checked, indeterminate: false, dirty_checked: false,
        max_length: if kind==Kind::TextArea{textarea_max_length(doc.attr(node,"maxlength"))}else if kind==Kind::Text{input_max_length(doc.attr(node,"maxlength"))}else{doc.attr(node, "maxlength").and_then(|value| value.parse().ok()).unwrap_or(MAX_VALUE_UNITS).min(MAX_VALUE_UNITS)},
        tab_index: doc.attr(node, "tabindex").and_then(parse_tab_index).unwrap_or(0), select: None,
        button_element: false, initial, initially_checked: checked, image_point: (0, 0) }, retained))
}

// Logical payload limits and retained allocation admission are separate budgets.
fn select_retained_payload(control: &Control) -> Result<usize, String> {
    let mut bytes = control.name.capacity().checked_add(control.initial.capacity())
        .and_then(|n| n.checked_add(control.caption.capacity()))
        .and_then(|n| n.checked_add(control.value.chars.capacity().checked_mul(std::mem::size_of::<char>())?))
        .ok_or("Select retained payload overflow.")?;
    if let Some(select) = &control.select {
        for option in &select.options {
            bytes = bytes.checked_add(option.value.capacity()).and_then(|n| n.checked_add(option.label.capacity()))
                .ok_or("Select retained option payload overflow.")?;
        }
        for row in &select.rows {
            if let SelectRow::Group { label, .. } = row {
                bytes = bytes.checked_add(label.capacity()).ok_or("Select retained group payload overflow.")?;
            }
        }
    }
    Ok(bytes)
}

fn native_select_control(doc: &Document, node: usize, identity: usize, selected: SelectState) -> Result<(Control, usize, usize), String> {
    let name = doc.attr(node, "name").unwrap_or("");
    let mut control = Control { owner: None, group_root: identity, kind: Kind::Select, value: Editor::default(), password: false, text_state: TextInputState::Plain, dirty_value: false, last_value_change_user: false, name: name.into(),
        caption: String::new(), disabled: doc.attr(node, "disabled").is_some(), readonly: false,
        required: doc.attr(node, "required").is_some(), checked: false, indeterminate: false, dirty_checked: false, max_length: MAX_VALUE_UNITS,
        tab_index: doc.attr(node, "tabindex").and_then(parse_tab_index).unwrap_or(0),
        select: Some(selected), button_element: false, initial: String::new(), initially_checked: false, image_point: (0, 0) };
    let initial = control.select.as_ref().unwrap().selected;
    control.set_selection(initial);
    let extra = name.len().checked_add(select_bytes(&control)).and_then(|bytes| bytes.checked_add(control.caption.len()))
        .and_then(|bytes| bytes.checked_add(control.value.chars.len().saturating_mul(std::mem::size_of::<char>())))
        .ok_or("Select retained payload overflow.")?;
    let retained = select_retained_payload(&control)?;
    Ok((control, extra, retained))
}

impl Forms {
    /// A bare main-document HTML textarea starts with an empty native editor,
    /// even before its first tree edge. The DOM owner publishes this staged
    /// record together with the new node after all resource checks succeed.
    pub(crate) fn prepare_created_textarea(&self, node: usize) -> Result<SelectFormPlan, String> {
        if self.limited || self.controls.len() >= MAX_CONTROLS || self.controls.contains_key(&node) {
            return Err("Native form control limit or identity conflict before TEXTAREA creation.".into());
        }
        self.text_payload(None)?;
        let control = Control {
            owner: None, group_root: node, kind: Kind::TextArea, value: Editor::default(),
            password: false, text_state: TextInputState::Plain, dirty_value: false,
            last_value_change_user: false, name: String::new(), caption: String::new(),
            disabled: false, readonly: false, required: false, checked: false,
            indeterminate: false, dirty_checked: false, max_length: textarea_max_length(None), tab_index: 0,
            select: None, button_element: false, initial: String::new(),
            initially_checked: false, image_point: (0, 0),
        };
        let mut plan = SelectFormPlan::default();
        // Same conservative map-slot allowance as other native admissions;
        // the empty editor and strings have no separately allocated payload.
        plan.retained_bytes = 16usize.checked_mul(std::mem::size_of::<(usize, Control)>())
            .ok_or("TEXTAREA native backing allowance overflow.")?;
        plan.additions.insert(node, control);
        Ok(plan)
    }

    // Stage one direct OPTION or OPTGROUP edge, or same-parent relocation.
    // Live selectedness and dirty/default state survive by native node identity.
    pub(crate) fn prepare_select_option_change(&self, doc:&Document, parent:usize, child:usize, children:&[usize])->Result<SelectFormPlan,String>{
        self.prepare_select_projected_change(doc, parent, parent, child, children, None)
    }

    pub(crate) fn prepare_select_group_option_change(&self, doc:&Document, select:usize, group:usize, child:usize, children:&[usize])->Result<SelectFormPlan,String>{
        if tag(doc,group)!="optgroup" || doc.nodes[group].namespace!=crate::html::Namespace::Html
            || !doc.nodes[select].children.contains(&group) || !self.controls.contains_key(&select) {
            return Err("Grouped OPTION change requires its existing native SELECT owner.".into());
        }
        self.prepare_select_projected_change(doc, select, group, child, children, None)
    }

    // Reclassify one existing option inside its genuine one-level SELECT.
    // Both old and new parent lists are projected before either DOM edge changes.
    pub(crate) fn prepare_select_option_reparent(&self, doc:&Document, select:usize, destination:usize, source:usize, child:usize, children:&[usize])->Result<SelectFormPlan,String>{
        let member=|node:usize|node==select || doc.nodes.get(node).is_some_and(|n|
            n.namespace==crate::html::Namespace::Html && tag(doc,node)=="optgroup" && doc.nodes[select].children.iter().filter(|&&n|n==node).count()==1);
        if doc.nodes.get(select).is_none() || !self.controls.get(&select).is_some_and(|c|c.kind==Kind::Select&&c.select.is_some())
            || source==destination || !member(source) || !member(destination)
            || doc.nodes.get(child).is_none_or(|n|n.namespace!=crate::html::Namespace::Html||tag(doc,child)!="option")
            || doc.nodes[source].children.iter().filter(|&&n|n==child).count()!=1
            || doc.nodes[destination].children.contains(&child) {
            return Err("OPTION reclassification requires two parents in one native SELECT.".into());
        }
        self.prepare_select_projected_change(doc,select,destination,child,children,Some(source))
    }

    /// Stage both native owners before an OPTION or whole OPTGROUP edge commits.
    pub(crate) fn prepare_select_option_transfer(&self, doc:&Document, destination:usize, destination_parent:usize, source:usize, source_parent:usize, child:usize, children:&[usize])->Result<SelectFormPlan,String>{
        self.prepare_select_option_transfer_inner(doc,destination,destination_parent,source,source_parent,child,children,false)
    }

    // Bridge additionally proves this is an original, detached, empty SELECT.
    pub(crate) fn prepare_select_option_transfer_admission(&self, doc:&Document, destination:usize, source:usize, source_parent:usize, child:usize, children:&[usize])->Result<SelectFormPlan,String>{
        self.prepare_select_option_transfer_inner(doc,destination,destination,source,source_parent,child,children,true)
    }

    fn prepare_select_option_transfer_inner(&self, doc:&Document, destination:usize, destination_parent:usize, source:usize, source_parent:usize, child:usize, children:&[usize], admission:bool)->Result<SelectFormPlan,String>{
        let birth=admission && destination==destination_parent && !self.controls.contains_key(&destination)
            && doc.nodes.get(destination).is_some_and(|n|n.children.is_empty()) && doc.attr(destination,"form").is_none();
        if admission&&!birth{return Err("First SELECT transfer requires an empty unowned destination.".into());}
        let whole_group=!admission && destination_parent==destination && source_parent==source
            && doc.nodes.get(child).is_some_and(|n|n.namespace==crate::html::Namespace::Html && tag(doc,child)=="optgroup");
        let member=|owner:usize,parent:usize|parent==owner || doc.nodes.get(parent).is_some_and(|n|
            n.namespace==crate::html::Namespace::Html && tag(doc,parent)=="optgroup" && doc.nodes[owner].children.iter().filter(|&&n|n==parent).count()==1);
        if source==destination || [source,destination].iter().any(|&owner|
            doc.nodes.get(owner).is_none_or(|n|n.namespace!=crate::html::Namespace::Html||tag(doc,owner)!="select")
            || !(birth&&owner==destination) && !self.controls.get(&owner).is_some_and(|c|c.kind==Kind::Select&&c.select.is_some()))
            || !member(source,source_parent) || !member(destination,destination_parent)
            || doc.nodes.get(child).is_none_or(|n|n.namespace!=crate::html::Namespace::Html|| !(tag(doc,child)=="option" || whole_group))
            || doc.nodes[source_parent].children.iter().filter(|&&n|n==child).count()!=1
            || doc.nodes[destination_parent].children.contains(&child) {
            return Err("OPTION transfer requires two genuine native SELECT owners.".into());
        }
        let prior=self.controls[&source].select.as_ref().unwrap();
        if !whole_group && !prior.options.iter().any(|o|o.node==child) {
            return Err("OPTION transfer has no source native identity.".into());
        }
        let mut remaining=Vec::new();remaining.try_reserve_exact(doc.nodes[source_parent].children.len()).map_err(|_|"Cannot reserve OPTION transfer source.")?;
        remaining.extend(doc.nodes[source_parent].children.iter().copied().filter(|n|*n!=child));
        // Check the joint final totals, not an intermediate duplicated option.
        let mut source_plan=self.prepare_select_projected_change_inner(doc,source,source_parent,child,&remaining,None,None,None,true)?;
        let mut plan=self.prepare_select_projected_change_inner(doc,destination,destination_parent,child,children,None,Some(&source_plan),Some((prior,child)),false)?;
        plan.retained_bytes=plan.retained_bytes.checked_add(source_plan.retained_bytes).ok_or("Joint SELECT backing overflow.")?;
        plan.additions.append(&mut source_plan.additions);Ok(plan)
    }

    fn prepare_select_projected_change(&self, doc:&Document, parent:usize, mutation_parent:usize, child:usize, children:&[usize], source_parent:Option<usize>)->Result<SelectFormPlan,String>{
        self.prepare_select_projected_change_inner(doc,parent,mutation_parent,child,children,source_parent,None,None,false)
    }

    fn prepare_select_projected_change_inner(&self, doc:&Document, parent:usize, mutation_parent:usize, child:usize, children:&[usize], source_parent:Option<usize>, projected_other:Option<&SelectFormPlan>, incoming:Option<(&SelectState,usize)>, joint_source:bool)->Result<SelectFormPlan,String>{
        let grouped=mutation_parent!=parent;
        if self.limited || self.controls.contains_key(&child)
            || self.controls.get(&parent).is_some_and(|c|c.kind!=Kind::Select||c.select.is_none())
            || !self.controls.contains_key(&parent)&&self.controls.len()>=MAX_CONTROLS {
            return Err("Native form limit or identity conflict before SELECT change.".into());
        }
        let before=&doc.nodes.get(mutation_parent).ok_or("Invalid SELECT edge identity.")?.children;
        let mut source_children=Vec::new();
        if let Some(source)=source_parent {
            source_children.try_reserve_exact(doc.nodes[source].children.len()).map_err(|_|"Cannot reserve SELECT source projection.")?;
            source_children.extend(doc.nodes[source].children.iter().copied().filter(|n|*n!=child));
        }
        let roots=if grouped{if source_parent==Some(parent){source_children.as_slice()}else{doc.nodes[parent].children.as_slice()}}else{children};
        let projected_groups=[(mutation_parent,children),(source_parent.unwrap_or(parent),source_children.as_slice())];
        let group_options=|node|projected_groups.iter().find(|(group,_)|*group==node).map_or(doc.nodes[node].children.as_slice(),|(_,children)|*children);
        let inserting=children.len()==before.len()+1 && !before.contains(&child)
            && children.iter().copied().filter(|n|*n!=child).eq(before.iter().copied());
        let removing=children.len()+1==before.len() && before.contains(&child)
            && before.iter().copied().filter(|n|*n!=child).eq(children.iter().copied());
        let moving=children.len()==before.len() && before.iter().filter(|&&n|n==child).count()==1
            && children.iter().filter(|&&n|n==child).count()==1
            && before.iter().copied().filter(|n|*n!=child).eq(children.iter().copied().filter(|n|*n!=child));
        if doc.nodes[parent].namespace!=crate::html::Namespace::Html || tag(doc,parent)!="select"
            || doc.attr(parent,"multiple").is_some() || doc.attr(parent,"size").is_some_and(|v|v!="1")
            || !inserting&&!removing&&!moving || doc.nodes.get(child).is_none_or(|node|node.namespace!=crate::html::Namespace::Html|| !(tag(doc,child)=="option" || !grouped && tag(doc,child)=="optgroup")) {return Err("SELECT change requires a direct OPTION or one-level OPTGROUP edge.".into());}
        // Validate both old and prospective leaves, including removed choices.
        for &root in doc.nodes[parent].children.iter().chain(roots) {
            let item=doc.nodes.get(root).ok_or("Invalid SELECT child identity.")?;
            if item.namespace==crate::html::Namespace::None && item.children.is_empty() && matches!(item.kind,NodeKind::Text(_)|NodeKind::Comment(_)){continue;}
            let group=item.namespace==crate::html::Namespace::Html && tag(doc,root)=="optgroup";
            let options=if group{group_options(root)}else{std::slice::from_ref(&root)};
            for option in options.iter().copied().chain((grouped && root==mutation_parent).then_some(before.as_slice()).into_iter().flatten().copied()) {
                let node=doc.nodes.get(option).ok_or("Invalid OPTION identity.")?;
                if group && node.namespace==crate::html::Namespace::None && node.children.is_empty() && matches!(node.kind,NodeKind::Text(_)|NodeKind::Comment(_)){continue;}
                if node.namespace!=crate::html::Namespace::Html || tag(doc,option)!="option" || node.children.len()>1
                    || node.children.iter().any(|&n|doc.nodes.get(n).is_none_or(|n|n.namespace!=crate::html::Namespace::None||!n.children.is_empty()||!matches!(n.kind,NodeKind::Text(_)))) {
                    return Err("SELECT change accepts OPTION text and one OPTGROUP level only.".into());
                }
            }
        }
        let old_control=self.controls.get(&parent);let old=old_control.and_then(|c|c.select.as_ref());
        let option_nodes=||doc.nodes[parent].children.iter().flat_map(|node|{
            let group=(tag(doc,*node)=="optgroup").then_some(*node);
            let options=if group.is_some(){doc.nodes[*node].children.as_slice()}else{std::slice::from_ref(node)};
            options.iter().copied().filter(|&node|tag(doc,node)=="option").map(move|node|(node,group))
        });
        if old.is_some_and(|s|s.options.len()!=option_nodes().count()||s.options.iter().zip(option_nodes()).any(|(o,(n,group))|o.node!=n || o.group!=group)) {
            return Err("Existing SELECT option identities differ from the DOM.".into());
        }
        let others=self.controls.iter().filter(|(n,_)|**n!=parent).map(|(n,c)|(n,projected_other.and_then(|p|p.additions.get(n)).unwrap_or(c)));
        let count=roots.iter().flat_map(|node|if tag(doc,*node)=="optgroup"{group_options(*node)}else{std::slice::from_ref(node)}).filter(|&&node|tag(doc,node)=="option").count();
        let options=others.clone().filter_map(|(_,c)|c.select.as_ref()).fold(count,|n,s|n.saturating_add(s.options.len()));
        if !joint_source&&options>MAX_TOTAL_OPTIONS||count>MAX_SELECT_OPTIONS{return Err("Native SELECT option limit reached before change.".into());}
        let bytes=others.fold(0usize,|n,(_,c)|n.saturating_add(c.name.len()).saturating_add(c.initial.len().max(c.value.chars.iter().map(|ch|ch.len_utf8()).sum::<usize>())).saturating_add(select_bytes(c)));
        let(mut selected,limited,_)=select_state_for_projection(doc,roots,&projected_groups);if limited{return Err("Prospective SELECT state exceeds native limits.".into());}
        if old.is_some()||incoming.is_some() {
            let mut last=None;let mut incoming_selected=None;
            for (index,next) in selected.options.iter_mut().enumerate() {
                if let Some((at,prior))=old.and_then(|old|old.options.iter().enumerate().find(|(_,o)|o.node==next.node)) {
                    next.dirty_selected=prior.dirty_selected;next.default_selected=prior.default_selected;
                    if old.is_some_and(|old|old.selected==Some(at)){last=Some(index);}
                } else if let Some((prior,is_selected))=incoming.and_then(|(state,root)|
                    state.options.iter().enumerate().find(|(_,o)|o.node==next.node && (o.node==root || o.group==Some(root)))
                        .map(|(at,o)|(o,state.selected==Some(at)))) {
                    next.dirty_selected=prior.dirty_selected;next.default_selected=prior.default_selected;
                    if is_selected{incoming_selected=Some(index);}
                } else if inserting&&next.default_selected {last=Some(index);}
            }
            // A move changes order, not selectedness, including an explicitly
            // empty selection. Insertion/removal retain their normalization.
            let last=incoming_selected.or(last);
            selected.selected=if moving||source_parent.is_some(){last}else{last.or_else(||selected.options.iter().position(|o|!o.disabled))};
            selected.initially_selected=selected.options.iter().rposition(|o|o.default_selected);
        }
        let backing=16usize.checked_mul(std::mem::size_of::<(usize,Control)>())
            .and_then(|n|n.checked_add(selected.options.capacity().checked_mul(std::mem::size_of::<SelectOption>())?))
            .and_then(|n|n.checked_add(selected.rows.capacity().checked_mul(std::mem::size_of::<SelectRow>())?)).ok_or("SELECT backing overflow.")?;
        let(mut control,extra,retained)=native_select_control(doc,parent,parent,selected)?;
        if let Some(old)=old_control {
            control.owner=old.owner;control.group_root=old.group_root;control.disabled=old.disabled;
            control.readonly=old.readonly;control.required=old.required;control.tab_index=old.tab_index;
            control.dirty_value=old.dirty_value;control.last_value_change_user=old.last_value_change_user;
            control.checked=old.checked;control.indeterminate=old.indeterminate;control.dirty_checked=old.dirty_checked;
            control.initially_checked=old.initially_checked;control.image_point=old.image_point;control.max_length=old.max_length;
        }
        if !joint_source&&bytes.checked_add(extra).is_none_or(|n|n>MAX_TOTAL_VALUE_BYTES){return Err("Prospective SELECT payload exceeds native limits.".into());}
        let mut plan=SelectFormPlan::default();plan.retained_bytes=backing.checked_add(retained).ok_or("SELECT retained backing overflow.")?;
        plan.additions.insert(parent,control);Ok(plan)
    }

    pub(crate) fn prepare_selects(&self, fragment: Option<(&Document, usize)>) -> Result<SelectFormPlan, String> {
        if self.limited { return Err("Native form limits already exceeded; no select was admitted.".into()); }
        let mut plan = SelectFormPlan { additions: BTreeMap::new(), metadata: Vec::new(), radio_checked: Vec::new(), retained_bytes: 0 };
        let mut options: usize = self.controls.values().filter_map(|control| control.select.as_ref()).map(|select| select.options.len()).sum();
        let mut bytes: usize = self.controls.values().map(|control| control.name.len()
            + control.initial.len().max(control.value.chars.iter().map(|ch| ch.len_utf8()).sum::<usize>())
            + select_bytes(control)).sum();
        if bytes > MAX_TOTAL_VALUE_BYTES || options > MAX_TOTAL_OPTIONS {
            return Err("Existing native form payload exceeds its limits; no fragment control was admitted.".into());
        }
        if let Some((doc, base)) = fragment {
            if base == 0 || base.checked_add(doc.nodes.len().saturating_sub(1)).is_none() { return Err("Select native identity range overflow.".into()); }
            let mut buttons=Vec::new();
            for local in 1..doc.nodes.len() {
                let name = tag(doc, local);
                if name=="button"{buttons.try_reserve(1).map_err(|_|"Fragment BUTTON plan reservation failed.")?;buttons.push(local);continue;}
                if matches!(name, "input" | "textarea") {
                    let textarea = name == "textarea";
                    let checkbox = fragment_checkbox_input(doc, local);
                    let supported = if textarea { textarea_content(doc, local).is_some() }
                        else { checkbox || fragment_text_input(doc, local) };
                    if !supported {
                        return Err("Fragment requires an ordinary HTML textarea or text/checkbox INPUT.".into());
                    }
                    if doc.attr(local, "form").is_some() {
                        return Err("Explicit form association on a new fragment control is not implemented.".into());
                    }
                    if self.controls.len().saturating_add(plan.additions.len()) >= MAX_CONTROLS {
                        return Err("Native form control limit reached before fragment editor admission.".into());
                    }
                    let normalized;
                    let initial = if textarea {
                        let (text, limited) = textarea_initial(doc, local);
                        if limited { return Err("Fragment TEXTAREA default exceeds the native editor limit.".into()); }
                        normalized = text;
                        normalized.as_str()
                    } else { doc.attr(local, "value").unwrap_or(if checkbox { "on" } else { "" }) };
                    let name = doc.attr(local, "name").unwrap_or("");
                    bytes = bytes.checked_add(initial.len()).and_then(|bytes| bytes.checked_add(name.len()))
                        .ok_or("Fragment editor payload accounting overflow.")?;
                    if bytes > MAX_TOTAL_VALUE_BYTES {
                        return Err("Fragment editor name or form payload limit reached; no control was admitted.".into());
                    }
                    let (control, extra) = if checkbox || textarea {
                        let kind = if textarea { Kind::TextArea } else { Kind::Checkbox };
                        fragment_editor_control(doc, local, kind, name, initial)?
                    } else { text_inputs::text_control(doc, local, name, initial, None)? };
                    plan.retained_bytes = plan.retained_bytes.checked_add(extra).ok_or("Native fragment retained payload overflow.")?;
                    plan.additions.insert(base + local - 1, control);
                    continue;
                }
                if name != "select" { continue; }
                if doc.nodes[local].namespace != crate::html::Namespace::Html || kind(doc, local) != Some(Kind::Select) {
                    return Err("Dynamic select currently requires a conventional single-select control.".into());
                }
                // Explicit form reassociation depends on prospective document
                // ID order; keep this separate rather than guess an owner.
                if doc.attr(local, "form").is_some() {
                    return Err("Explicit form association on a new fragment select is not implemented.".into());
                }
                if self.controls.len().saturating_add(plan.additions.len()) >= MAX_CONTROLS {
                    return Err("Native form control limit reached before select admission.".into());
                }
                let (mut selected, limited, payload) = select_state(doc, local);
                let name = doc.attr(local, "name").unwrap_or("");
                options = options.checked_add(selected.options.len()).ok_or("Select option count overflow.")?;
                bytes = bytes.checked_add(payload).and_then(|bytes| bytes.checked_add(name.len())).ok_or("Select payload accounting overflow.")?;
                if limited || options > MAX_TOTAL_OPTIONS || name.len() > MAX_QUERY || bytes > MAX_TOTAL_VALUE_BYTES {
                    return Err("Dynamic select value, option or form payload limit reached.".into());
                }
                for option in &mut selected.options {
                    option.node += base - 1;
                    option.group = option.group.map(|node| node + base - 1);
                }
                for row in &mut selected.rows { if let SelectRow::Group { node, .. } = row { *node += base - 1; } }
                let (control, _, retained) = native_select_control(doc, local, base + local - 1, selected)?;
                plan.retained_bytes = plan.retained_bytes.checked_add(retained).ok_or("Select retained payload overflow.")?;
                plan.additions.insert(base + local - 1, control);
            }
            if !buttons.is_empty(){self.add_fragment_buttons(doc,base,&buttons,&mut plan)?;}
        }
        plan.metadata.try_reserve(self.controls.len().saturating_add(plan.additions.len())).map_err(|_| "Select metadata reservation failed.")?;
        Ok(plan)
    }

    // Arena IDs describe allocation, not current tree order. Traversing only
    // the connected document also excludes saved detached controls from submit.
    pub(super) fn submission_order(&self, doc: &Document) -> Result<Vec<usize>, String> {
        self.control_tree_order(doc,if doc.nodes.is_empty() {&[]} else {&[0]})
    }

    pub(super) fn control_tree_order(&self, doc: &Document, roots: &[usize]) -> Result<Vec<usize>, String> {
        self.control_tree_order_with_poll(doc, roots, || Ok(()))
    }

    pub(crate) fn control_tree_order_with_poll(
        &self, doc: &Document, roots: &[usize], mut poll: impl FnMut() -> Result<(), String>,
    ) -> Result<Vec<usize>, String> {
        if roots.len()>doc.nodes.len() || roots.iter().any(|&root|root>=doc.nodes.len()) {
            return Err("Native control tree root is invalid; no values were changed.".into());
        }
        let mut order = Vec::new();
        order.try_reserve_exact(self.controls.len()).map_err(|_| "Submission order reservation failed.")?;
        let mut seen = Vec::new();
        seen.try_reserve_exact(doc.nodes.len()).map_err(|_| "Submission topology reservation failed.")?;
        seen.resize(doc.nodes.len(), false);
        let mut stack = Vec::new();
        stack.try_reserve_exact(doc.nodes.len()).map_err(|_| "Submission walk reservation failed.")?;
        stack.extend(roots.iter().rev().copied());
        while let Some(node) = stack.pop() {
            poll()?;
            if node >= doc.nodes.len() || seen[node] { return Err("Submission topology is invalid; nothing was submitted.".into()); }
            seen[node] = true;
            if self.controls.contains_key(&node) { order.push(node); }
            stack.extend(doc.nodes[node].children.iter().rev().copied());
        }
        Ok(order)
    }
}

#[cfg(test)]
mod select_option_construction_capacity_tests {
    use super::*;
    #[test]
    fn select_option_construction_accounts_real_owned_capacities() {
        let value = "😀".repeat(2046) + "ab";
        let doc = crate::html::parse(&format!("<select id=s></select><option id=o value='{value}'>Label</option>"));
        let select = (0..doc.nodes.len()).find(|&n| doc.attr(n,"id") == Some("s")).unwrap();
        let option = (0..doc.nodes.len()).find(|&n| doc.attr(n,"id") == Some("o")).unwrap();
        let mut forms = Forms::new(&doc); forms.controls.remove(&select);
        let plan = forms.prepare_select_option_change(&doc,select,option,&[option]).unwrap();
        let control = &plan.additions[&select]; let state = control.select.as_ref().unwrap();
        assert!(control.value.chars.capacity() > control.value.chars.len(), "fixture must exercise real iterator allocation slack");
        let payload = control.name.capacity() + control.initial.capacity() + control.caption.capacity()
            + control.value.chars.capacity() * std::mem::size_of::<char>()
            + state.options.iter().map(|o| o.value.capacity()+o.label.capacity()).sum::<usize>()
            + state.rows.iter().map(|row| match row { SelectRow::Group { label,.. } => label.capacity(), _ => 0 }).sum::<usize>();
        let backing = 16 * std::mem::size_of::<(usize,Control)>()
            + state.options.capacity() * std::mem::size_of::<SelectOption>()
            + state.rows.capacity() * std::mem::size_of::<SelectRow>();
        assert!(plan.retained_bytes >= backing + payload);
    }
}

#[cfg(test)]
#[path = "forms_select_fragment_tests.rs"]
mod tests;

#[cfg(test)]
mod created_textarea_native_limits_tests {
    use super::*;
    #[test]
    fn created_textarea_native_capacity_identity_and_payload_refuse_without_commit() {
        let mut forms=Forms::new(&crate::html::parse("<textarea>seed</textarea><input value=neighbor>"));let node=usize::MAX;
        forms.limited=true;assert!(forms.prepare_created_textarea(node).is_err());forms.limited=false;
        let plan=forms.prepare_created_textarea(node).unwrap();plan.commit(&mut forms);
        let count=forms.controls.len();assert!(forms.prepare_created_textarea(node).is_err());assert_eq!(forms.controls.len(),count);
        let existing=*forms.controls.keys().next().unwrap();forms.controls.get_mut(&existing).unwrap().name="x".repeat(MAX_QUERY+1);
        assert!(forms.prepare_created_textarea(node-1).is_err());forms.controls.get_mut(&existing).unwrap().name=String::new();
        for n in count..MAX_CONTROLS {forms.prepare_created_textarea(node-1-n).unwrap().commit(&mut forms);}
        assert_eq!(forms.controls.len(),MAX_CONTROLS);assert!(forms.prepare_created_textarea(usize::MAX/2).is_err());
    }
}


#[cfg(test)]
mod formatted_options_capacity_tests {
 use super::*;
 #[test]
 fn formatted_options_count_native_choices_instead_of_text_children(){
  for count in [MAX_SELECT_OPTIONS-1,MAX_SELECT_OPTIONS]{
   let doc=crate::html::parse(&format!("<select id=s>\n{}</select><option id=new value=new>New</option>","<option value=x>X</option>\n".repeat(count)));
   let s=(0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some("s")).unwrap();let new=(0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some("new")).unwrap();let forms=Forms::new(&doc);assert!(!forms.limited);assert!(doc.nodes[s].children.len()>MAX_SELECT_OPTIONS);
   let mut children=doc.nodes[s].children.clone();children.insert(0,new);let plan=forms.prepare_select_option_change(&doc,s,new,&children);
   if count<MAX_SELECT_OPTIONS{let plan=plan.unwrap();assert_eq!(plan.additions[&s].select.as_ref().unwrap().options.len(),MAX_SELECT_OPTIONS);}else{assert!(plan.is_err());}
   assert_eq!(forms.controls[&s].select.as_ref().unwrap().options.len(),count);
  }
 }
}


#[cfg(test)]
mod comment_anchored_options_capacity_tests {
 use super::*;
 #[test]
 fn comment_anchors_do_not_consume_native_option_capacity(){
  for count in [MAX_SELECT_OPTIONS-1,MAX_SELECT_OPTIONS]{
   let doc=crate::html::parse(&format!("<select id=s>\n{}</select><option id=new value=new>New</option>","<option value=x>X</option><!--anchor-->".repeat(count)));
   let s=(0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some("s")).unwrap();let new=(0..doc.nodes.len()).find(|&n|doc.attr(n,"id")==Some("new")).unwrap();let forms=Forms::new(&doc);assert!(!forms.limited);assert!(doc.nodes[s].children.len()>MAX_SELECT_OPTIONS);
   let mut children=doc.nodes[s].children.clone();children.insert(0,new);let plan=forms.prepare_select_option_change(&doc,s,new,&children);
   if count<MAX_SELECT_OPTIONS{let plan=plan.unwrap();assert_eq!(plan.additions[&s].select.as_ref().unwrap().options.len(),MAX_SELECT_OPTIONS);}else{assert!(plan.is_err());}
   assert_eq!(forms.controls[&s].select.as_ref().unwrap().options.len(),count);
  }
 }
}
