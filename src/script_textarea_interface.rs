//! Canonical textarea identity/value over the existing admitted native editor.
//! https://html.spec.whatwg.org/multipage/form-elements.html#htmltextareaelement
use super::*;
pub(super) fn accessor(method: &str) -> Option<(&'static str, bool)> {
    match method {
        crate::javascript::TEXTAREA_VALUE_GET => Some(("value", false)),
        crate::javascript::TEXTAREA_VALUE_SET => Some(("value", true)),
        "\0HTMLTextAreaElement.get.selectionDirection" => Some(("selectionDirection", false)),
        "\0HTMLTextAreaElement.set.selectionDirection" => Some(("selectionDirection", true)),
        "\0HTMLTextAreaElement.get.selectionStart" => Some(("selectionStart", false)),
        "\0HTMLTextAreaElement.set.selectionStart" => Some(("selectionStart", true)),
        "\0HTMLTextAreaElement.get.selectionEnd" => Some(("selectionEnd", false)),
        "\0HTMLTextAreaElement.set.selectionEnd" => Some(("selectionEnd", true)),
        _ => None,
    }
}
impl Bridge<'_> {
    pub(super) fn textarea_selection_read(&mut self, object: u32, property: &str) -> Result<Value, String> {
        self.validate_textarea_value(object).map_err(|(_, reason)| reason)?;
        let node = self.node(object)?;
        self.state.work(1)?;
        script_text_content::deadline(self.state)?;
        let control = self.forms.controls.get(&node)
            .filter(|control| control.kind == Kind::TextArea)
            .ok_or("Textarea selection reads require an existing native editor.")?;
        self.state.work(control.value.chars.len())?;
        script_text_content::deadline(self.state)?;
        let range = control.value.range();
        let boundary = if property == "selectionStart" { range.start } else { range.end };
        // Native editor extents count scalars; DOM API offsets count UTF-16 units.
        let offset: usize = control.value.chars[..boundary].iter().map(|ch| ch.len_utf16()).sum();
        Ok(Value::Number(offset as f64))
    }
    pub(super) fn textarea_value_receiver(&self, object: u32) -> bool {
        self.class_list_element_receiver(object)
            && node_index(object).is_some_and(|node| self.owned_native_textarea(node))
    }
    pub(super) fn textarea_value_member(&self, object: u32, property: &str) -> bool {
        property == "value" && self.textarea_value_receiver(object)
    }
    pub(super) fn textarea_selection_member(&self, object: u32, property: &str) -> bool {
        matches!(property, "selectionStart" | "selectionEnd" | "selectionDirection") && self.textarea_value_receiver(object)
    }
    pub(super) fn validate_textarea_value(
        &self,
        object: u32,
    ) -> Result<(), (&'static str, String)> {
        if self.textarea_value_receiver(object) {
            Ok(())
        } else if self.inert_interface(object) == Some("HTMLTextAreaElement") {
            Err((
                "NotSupportedError",
                "Inert textarea values have no native editor state.".into(),
            ))
        } else {
            Err((
                "TypeError",
                "Textarea value requires a genuine admitted native textarea.".into(),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (Document, Forms, Page) {
        let mut doc=crate::html::parse_loaded_document("<html><body><form id=f><textarea id=area name=q maxlength=3 readonly>default\r\nline</textarea><input id=neighbor value=seed></form></body></html>",&||Ok(())).unwrap();
        doc.scripting_enabled = true;
        let mut forms = Forms::new(&doc);
        let mut page = Page::new();
        let location = crate::navigation::address(
            "https://textarea-interface.test/start",
            &crate::navigation::Location::home(),
        )
        .unwrap();
        page.set_location(&location);
        page.set_resource_base(&location);
        assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
        run(&mut doc,&mut forms,&mut page,"var area=document.getElementById('area'),neighbor=document.getElementById('neighbor'),C=HTMLTextAreaElement,P=C.prototype,d=Object.getOwnPropertyDescriptor(P,'value'),get=d.get,set=d.set;");
        (doc, forms, page)
    }
    fn run(doc: &mut Document, forms: &mut Forms, page: &mut Page, source: &str) {
        let result = page.console_eval(doc, forms, source);
        assert_eq!(result.errors, 0, "{source}\n{}", page.report());
    }
    #[test]
    fn textarea_interface_genuine_identity_descriptors_value_editor_and_ordinary_overrides() {
        let (mut doc, mut forms, mut page) = fixture();
        run(
            &mut doc,
            &mut forms,
            &mut page,
            r#"
if(!(area instanceof C)||!(area instanceof HTMLElement)||area instanceof HTMLInputElement||area.constructor!==C||Object.getPrototypeOf(area)!==P||Object.getPrototypeOf(P)!==HTMLElement.prototype||Object.getPrototypeOf(C)!==HTMLElement||Object.prototype.toString.call(area)!=='[object HTMLTextAreaElement]')throw 'real textarea interface';
if(!d.enumerable||!d.configurable||d.get.name!=='get value'||d.set.name!=='set value'||get.length!==0||set.length!==1||Object.getOwnPropertyDescriptor(area,'value')!==undefined||Object.keys(area).indexOf('value')!==-1)throw 'IDL descriptors';
var count=0;for(var key in area){if(key==='value')count++;}if(count!==1)throw 'canonical enumerable value';
var original=area.defaultValue,calls=0;if(get.call(area)!=='default\nline')throw 'initial normalized value';
set.call(area,{toString:function(){calls++;return 'script\r\n😀';}});if(calls!==1||area.value!=='script\n😀'||area.defaultValue!==original||area.getAttribute('value')!==null||area.form!==document.getElementById('f'))throw 'actual native value/default distinction';
set.call(area,null);if(area.value!=='')throw 'LegacyNullToEmptyString';set.call(area);if(area.value!=='undefined')throw 'missing setter argument';
try{set.call(area,Symbol('value'));throw 'missing symbol failure';}catch(e){if(!(e instanceof TypeError))throw e;}if(area.value!=='undefined')throw 'symbol changed value';
Object.defineProperty(P,'value',{get:function(){return 'author';},set:function(value){this.setAttribute('data-probe',value);},enumerable:true,configurable:true});area.value='descriptor';
if(area.value!=='author'||area.getAttribute('data-probe')!=='descriptor'||get.call(area)!=='undefined')throw 'author prototype versus native slot';
Object.defineProperty(area,'value',{value:'own',writable:true,configurable:true});set.call(area,'native');if(area.value!=='own'||get.call(area)!=='native')throw 'own override versus saved setter';delete area.value;Object.defineProperty(P,'value',d);if(area.value!=='native')throw 'restored value';
var saved=C;delete window.HTMLTextAreaElement;if(!(area instanceof saved)||P.constructor!==saved)throw 'saved roots';
"#,
        );
        let node = doc
            .nodes
            .iter()
            .position(|node| matches!(&node.kind,NodeKind::Element{id:Some(id),..}if id=="area"))
            .unwrap();
        let control = &forms.controls[&node];
        assert_eq!(control.value.text(), "native");
        assert!(control.dirty_value);
        assert!(control.readonly);
    }
    #[test]
    fn textarea_interface_wrong_brand_inert_and_owner_guards_precede_conversion() {
        let (mut doc, mut forms, mut page) = fixture();
        run(
            &mut doc,
            &mut forms,
            &mut page,
            r#"
var calls=0;for(var bad of [{},document,neighbor,Object.create(P)]){try{set.call(bad,{toString:function(){calls++;return 'bad';}});throw 'missing brand refusal';}catch(e){if(!(e instanceof TypeError))throw e;}}
if(calls||area.value!=='default\nline')throw 'receiver refusal converted or mutated';
for(var call of [function(){new C();},function(){C();}]){try{call();throw 'missing illegal constructor';}catch(e){if(!(e instanceof TypeError))throw e;}}
var owner=document.implementation.createHTMLDocument('inert'),inert=owner.createElement('textarea');if(!(inert instanceof C)||inert.ownerDocument!==owner)throw 'real inert identity';
try{get.call(inert);throw 'fake inert editor value';}catch(e){if(!(e instanceof DOMException)||e.name!=='NotSupportedError')throw e;}
var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,read=w.Function('value','return value.value;');
if(w.HTMLTextAreaElement===C||area instanceof w.HTMLTextAreaElement||read(area)!==area.value)throw 'owner realm identity';
"#,
        );
        let before = forms.controls.len();
        let location = crate::navigation::address(
            "https://other-textarea.test/changed",
            &crate::navigation::Location::home(),
        )
        .unwrap();
        page.set_location(&location);
        let result = page.console_eval(&mut doc, &mut forms, "read(area);");
        assert_eq!(result.errors, 1, "{}", page.report());
        assert!(page.report().contains("origin"));
        assert_eq!(forms.controls.len(), before);
    }
    #[test]
    fn textarea_interface_saved_setter_refusal_preserves_real_editor_and_recovers() {
        let (mut doc, mut forms, mut page) = fixture();
        run(
            &mut doc,
            &mut forms,
            &mut page,
            "set.call(area,'kept value');",
        );
        let node = doc
            .nodes
            .iter()
            .position(|node| matches!(&node.kind,NodeKind::Element{id:Some(id),..}if id=="area"))
            .unwrap();
        {
            let e = &mut forms.controls.get_mut(&node).unwrap().value;
            e.cursor = 4;
            e.anchor = 1;
            e.offset = 2;
        }
        let capture = |forms: &Forms| {
            let c = &forms.controls[&node];
            (
                c.value.text(),
                c.value.cursor,
                c.value.anchor,
                c.value.offset,
                c.dirty_value,
                c.owner,
            )
        };
        let kept = capture(&forms);
        let retained = page.state.retained;
        let copies = page.state.limits.copy_bytes;
        page.state.limits.copy_bytes = 0;
        let result = page.console_eval(&mut doc, &mut forms, "set.call(area,'replacement');");
        assert_eq!(result.errors, 1, "{}", page.report());
        assert_eq!(capture(&forms), kept);
        assert_eq!(page.state.retained, retained);
        page.state.limits.copy_bytes = copies;
        let result = page.console_eval(&mut doc, &mut forms, r"set.call(area,'\uD800');");
        assert_eq!(result.errors, 1, "{}", page.report());
        assert_eq!(capture(&forms), kept);
        run(&mut doc,&mut forms,&mut page,"set.call(area,{toString:function(){set.call(area,'nested');return 'outer\\r\\nvalue';}});if(area.value!=='outer\\nvalue')throw 'reentrant native value setter';");
        assert_eq!(forms.controls[&node].value.text(), "outer\nvalue");
    }

    #[test]
    fn created_textarea_native_initial_state_value_defaults_and_connection() {
        let (mut doc, mut forms, mut page) = fixture();
        let count = forms.controls.len();
        run(&mut doc, &mut forms, &mut page, r#"
var fresh=document.createElement('TEXTAREA');
if(!(fresh instanceof HTMLTextAreaElement)||fresh.isConnected||fresh.parentNode!==null||fresh.form!==null||fresh.value!==''||fresh.defaultValue!==''||fresh.textLength!==0)throw 'fresh native textarea';
fresh.id='fresh';fresh.name='created';fresh.defaultValue='default\r\n😀';
if(fresh.value!=='default\n😀'||fresh.textLength!==10)throw 'clean native default';
fresh.value='live\r\n雪';fresh.defaultValue='reset';
if(fresh.value!=='live\n雪'||fresh.defaultValue!=='reset')throw 'dirty native value';
document.getElementById('f').appendChild(fresh);
if(!fresh.isConnected||fresh.form!==document.getElementById('f')||fresh.value!=='live\n雪')throw 'same connected native editor';
fresh.remove();if(fresh.isConnected||fresh.form!==null||fresh.value!=='live\n雪')throw 'same detached native editor';
document.getElementById('f').appendChild(fresh);
if(area.value!=='default\nline'||neighbor.value!=='seed')throw 'neighbor mutated';
"#);
        assert_eq!(forms.controls.len(), count+1);
        let node=doc.nodes.iter().position(|n|matches!(&n.kind,NodeKind::Element{id:Some(id),..}if id=="fresh")).unwrap();
        assert!(forms.controls[&node].dirty_value);
        forms.reset_in_document(&doc, forms.controls[&node].owner.unwrap()).unwrap();
        assert_eq!(forms.controls[&node].value.text(), "reset");
        assert!(!forms.controls[&node].dirty_value);
    }

    #[test]
    fn created_textarea_native_namespace_factory_and_inert_boundaries() {
        let (mut doc, mut forms, mut page)=fixture();let count=forms.controls.len();
        run(&mut doc,&mut forms,&mut page,r#"
var html='http://www.w3.org/1999/xhtml';
var named=document.createElementNS(html,'p:textarea');
if(!(named instanceof HTMLTextAreaElement)||named.value!==''||named.defaultValue!==''||named.form!==null)throw 'HTML namespace native admission';
var foreign=document.createElementNS('urn:foreign','textarea');
var upper=document.createElementNS(html,'TEXTAREA');
var inert=new Document().createElementNS(html,'textarea');
if(foreign instanceof HTMLTextAreaElement||upper instanceof HTMLTextAreaElement||inert.isConnected)throw 'namespace or inert confusion';
"#);
        assert_eq!(forms.controls.len(),count+1);
    }

    #[test]
    fn created_textarea_native_creation_refusals_publish_no_node_or_editor_and_recover() {
        for mode in 0..4 {
            let (mut doc,mut forms,mut page)=fixture();page.state.rebuild(&doc).unwrap();page.begin_job();
            let before=format!("{:?}",doc.nodes);let count=forms.controls.len();let retained=page.state.retained;
            let created=page.state.dom.created.clone();let detached=page.state.detached_nodes.clone();
            let node_limit=page.state.node_limit;let retained_limit=page.state.retained_limit;
            match mode {0=>page.state.host_work=0,1=>page.state.retained_limit=retained,2=>page.state.node_limit=doc.nodes.len(),_=>page.state.execution_deadline=Some(Instant::now())};
            let result=Bridge{doc:&mut doc,forms:&mut forms,state:&mut page.state}.create_dom_node(NodeKind::Element{tag:"textarea".into(),id:None,href:None,attrs:Vec::new(),expanded_name:Vec::new()});
            assert!(result.is_err(),"mode {mode}");assert_eq!(format!("{:?}",doc.nodes),before);assert_eq!(forms.controls.len(),count);
            assert_eq!(page.state.retained,retained);assert_eq!(page.state.dom.created,created);assert_eq!(page.state.detached_nodes,detached);
            page.state.node_limit=node_limit;page.state.retained_limit=retained_limit;page.state.execution_deadline=None;page.begin_job();
            run(&mut doc,&mut forms,&mut page,"var recovered=document.createElement('textarea');if(recovered.value!==''||recovered.defaultValue!=='')throw 'native admission recovery';");
            assert_eq!(forms.controls.len(),count+1);
        }
    }

}
