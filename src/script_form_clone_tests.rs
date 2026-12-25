//! Native form clone ownership, independent checkedness and atomic refusal.
use super::*;

fn fixture(markup: &str) -> (Document, Forms, Page) {
    let mut doc = crate::html::parse(markup);
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::for_test();
    let location = crate::navigation::address("https://form-clone.test/source", &crate::navigation::Location::home()).unwrap();
    page.set_location(&location); page.set_resource_base(&location);
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0, "{}", page.report());
    (doc, forms, page)
}
fn eval(d: &mut Document, f: &mut Forms, p: &mut Page, source: &str) {
    assert_eq!(p.console_eval(d, f, source).errors, 0, "{source}\n{}", p.report());
}
fn snapshot(d: &Document, f: &Forms, p: &Page) -> (usize, usize, usize, usize, usize) {
    (d.nodes.len(), f.controls.len(), p.state.dom.created.len(), p.state.retained, d.nodes.parents().len())
}

#[test]
fn form_clone_detached_owner_values_defaults_reset_and_original_identity() {
    let (mut d, mut f, mut p) = fixture("<html><body><form id=source action=/result><input name=note value=seed><input type=checkbox name=choice value=yes checked><textarea name=comment>initial</textarea></form></body></html>");
    eval(&mut d,&mut f,&mut p,r#"
        var source=document.getElementById('source'),text=source.firstChild,box=text.nextSibling,area=source.lastChild;
        text.value='live';box.checked=false;area.value='edited';
        var shallow=source.cloneNode(),copy=source.cloneNode(true),ct=copy.firstChild,cb=ct.nextSibling,ca=copy.lastChild;
        if(!(copy instanceof HTMLFormElement)||copy===source||copy.isConnected||copy.parentNode!==null||
           shallow.firstChild!==null||ct.form!==copy||cb.form!==copy||ca.form!==copy||
           ct.value!=='live'||ct.defaultValue!=='seed'||cb.checked||!cb.defaultChecked||ca.value!=='edited'||ca.defaultValue!=='initial')throw 'detached copy state';
        cb.defaultChecked=false;cb.defaultChecked=true;if(cb.checked)throw 'dirty checkedness lost';
        document.body.appendChild(copy);
        if(!copy.isConnected||ct.form!==copy||cb.form!==copy||ca.form!==copy||text.form!==source)throw 'connected owners';
        copy.reset();
        if(ct.value!=='seed'||!cb.checked||ca.value!=='initial'||text.value!=='live'||box.checked||area.value!=='edited')throw 'independent reset';
        document.body.removeChild(copy);
        if(copy.isConnected||ct.form!==copy||cb.form!==copy||ca.form!==copy)throw 'detached owner retained';
        var again=copy.cloneNode(true);if(again.firstChild.form!==again||again.firstChild===ct||again.lastChild.form!==again)throw 'second generation';
    "#);
}

#[test]
fn form_clone_checkbox_dirty_pristine_and_disabled_ancestry_are_independent() {
    let (mut d, mut f, mut p) = fixture("<html><body><fieldset disabled><input id=a type=checkbox checked required tabindex=3></fieldset><input id=b type=checkbox><input id=c type=checkbox checked></body></html>");
    eval(&mut d,&mut f,&mut p,r#"
        var a=document.getElementById('a'),b=document.getElementById('b'),c=document.getElementById('c');a.checked=false;b.checked=true;
        var ac=a.cloneNode(),ad=a.cloneNode(true),bc=b.cloneNode(true),cc=c.cloneNode();
        for(var x of [ac,ad]){if(x.checked||!x.defaultChecked||x.form!==null||x.disabled||!x.required||x.tabIndex!==3)throw 'dirty false copy';x.defaultChecked=false;x.defaultChecked=true;if(x.checked)throw 'false dirtiness';}
        bc.defaultChecked=true;bc.defaultChecked=false;if(!bc.checked||bc.defaultChecked)throw 'true dirtiness';
        cc.defaultChecked=false;if(cc.checked||!c.checked||a.checked||!b.checked)throw 'pristine or source changed';
        ac.checked=true;if(ad.checked||a.checked)throw 'checkbox copies share checkedness';
    "#);
    let inherited=(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some("a")).unwrap();
    assert!(f.controls[&inherited].disabled);
}

#[test]
fn form_clone_radio_group_uses_cloned_form_before_connection() {
    let (mut d, mut f, mut p) = fixture("<html><body><form id=f><input type=radio name=vote checked><input type=radio name=vote><input type=checkbox name=other checked></form></body></html>");
    eval(&mut d,&mut f,&mut p,r#"
        var original=document.getElementById('f'),copy=original.cloneNode(true),one=copy.firstChild,two=one.nextSibling;
        if(one.form!==copy||two.form!==copy||copy.lastChild.form!==copy)throw 'cloned native owners';
        two.checked=true;
        if(one.checked||!two.checked||!original.firstChild.checked||original.firstChild.nextSibling.checked)throw 'detached group isolation';
        copy.reset();if(!one.checked||two.checked||!copy.lastChild.checked)throw 'detached cloned form reset';
        var fragment=document.createDocumentFragment();fragment.appendChild(copy);
        var cloneFragment=fragment.cloneNode(true),nested=cloneFragment.firstChild;
        if(nested.firstChild.form!==nested||nested.firstChild.getRootNode()!==cloneFragment)throw 'fragment cloned owner';
        document.body.appendChild(cloneFragment);if(!nested.isConnected||nested.firstChild.form!==nested)throw 'fragment connection';
    "#);
}

#[test]
fn form_clone_unsupported_descendants_and_limits_publish_nothing() {
    let (mut d, mut f, mut p) = fixture("<html><body><form id=blocked><input type=checkbox checked><script type=application/json>{}</script></form><form id=good><input type=checkbox checked></form><input id=explicit type=checkbox form=good><svg><form id=foreign></form></svg></body></html>");
    for source in ["document.getElementById('blocked').cloneNode(true)"] {
        let before=snapshot(&d,&f,&p);
        assert_eq!(p.console_eval(&mut d,&mut f,source).errors,1,"{source}\n{}",p.report());
        assert_eq!(snapshot(&d,&f,&p),before);
    }
    eval(&mut d,&mut f,&mut p,"var lone=document.getElementById('explicit').cloneNode();if(lone.form!==null||lone.getAttribute('form')!=='good')throw 'a copy outside of the page has no form';var foreign=document.getElementById('foreign'),made=foreign.cloneNode();if(made===foreign||made.namespaceURI!=='http://www.w3.org/2000/svg'||made.localName!=='form'||made instanceof HTMLFormElement)throw 'an SVG element named form';");
    let limit=p.state.node_limit; p.state.node_limit=d.nodes.len()+1;
    let before=snapshot(&d,&f,&p);
    assert_eq!(p.console_eval(&mut d,&mut f,"document.getElementById('good').cloneNode(true)").errors,1,"{}",p.report());
    assert_eq!(snapshot(&d,&f,&p),before);p.state.node_limit=limit;
    eval(&mut d,&mut f,&mut p,"var copy=document.getElementById('good').cloneNode(true);if(!copy.firstChild.checked||copy.firstChild.form!==copy)throw 'retry';");
    assert!(!p.has_navigation_request()); assert!(p.take_dynamic_scripts().is_empty());
}

#[test]
fn form_clone_submit_uses_copy_values_without_changing_source() {
    let (mut d, mut f, mut p)=fixture("<html><body><form id=f action=/result method=get><input name=note value=seed><input type=checkbox name=choice value=yes checked></form></body></html>");
    eval(&mut d,&mut f,&mut p,r#"
        var original=document.getElementById('f');original.firstChild.value='source';original.lastChild.checked=false;
        var copy=original.cloneNode(true);document.body.appendChild(copy);copy.firstChild.value='copied';copy.lastChild.checked=true;
        copy.requestSubmit();if(original.firstChild.value!=='source'||original.lastChild.checked)throw 'source submission state changed';
    "#);
    assert_eq!(p.take_navigation().unwrap().target.display(),"https://form-clone.test/result?note=copied&choice=yes");
}

#[test]
fn form_clone_explicit_association_descendants_refuse_without_publishing_state() {
    for leaf in ["<input type=radio form=other name=vote checked>", "<textarea form=other name=note>seed</textarea>"] {
        let (mut d,mut f,mut p)=fixture(&format!("<html><body><form id=other></form><form id=source>{leaf}</form></body></html>"));
        eval(&mut d,&mut f,&mut p,"var source=document.getElementById('source');if(source.firstChild.form!==document.getElementById('other')||!source.isConnected)throw 'source association changed';var copy=source.cloneNode(true);if(copy.firstChild.getAttribute('form')!=='other'||copy.firstChild.form!==copy)throw 'a copy outside of the page has the form around it';document.body.appendChild(copy);if(copy.firstChild.form!==document.getElementById('other'))throw 'a copy in the page has the named form';copy.remove();var shell=source.cloneNode();if(shell.firstChild!==null)throw 'shallow form acquired descendants';");
    }
}
