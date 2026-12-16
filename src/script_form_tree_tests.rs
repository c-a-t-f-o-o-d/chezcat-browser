//! Native form hosts use the existing checked child-list transaction.
use super::*;

fn fixture(source: &str) -> (Document, Forms, Page) {
    let mut doc = crate::html::parse(source);
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::new();
    let location = crate::navigation::address("https://form-tree.test/source", &crate::navigation::Location::home()).unwrap();
    page.set_location(&location);
    page.set_resource_base(&location);
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
    (doc, forms, page)
}

fn run(doc: &mut Document, forms: &mut Forms, page: &mut Page, source: &str) {
    page.runtime.execute(source, &mut Bridge { doc, forms, state: &mut page.state }).unwrap();
}

const SOURCE: &str = "<!doctype html><html><body><form id=f action='/result'><input id=field name=q value=seed><input id=check type=checkbox name=choice value=yes checked><button id=send type=submit>Send</button></form><div id=mount></div><p id=anchor>anchor</p></body></html>";

#[test]
fn form_tree_created_host_connects_native_descendants_and_author_identity() {
    let (mut doc, mut forms, mut page) = fixture(SOURCE);
    run(&mut doc, &mut forms, &mut page, r#"
        var mount=document.getElementById('mount'),created=document.createElement('form'),input=document.createElement('input');
        var backing={value:7};created.authorRecord=backing;input.name='entry';input.value='ready';
        created.appendChild(input);mount.appendChild(created);
        if(!(created instanceof HTMLFormElement)||created.authorRecord!==backing||created.parentNode!==mount||!created.isConnected||input.form!==created||created.entry!==input||input.value!=='ready')throw 'native created form connection';
        mount.removeChild(created);
        if(created.isConnected||input.isConnected||input.form!==created||created.authorRecord!==backing)throw 'native detached identity';
        mount.insertBefore(created,null);
        if(!input.isConnected||input.form!==created||input.value!=='ready')throw 'native reconnect';
    "#);
}

#[test]
fn form_tree_parser_host_moves_preserve_values_checkedness_reset_and_submission() {
    let (mut doc, mut forms, mut page) = fixture(SOURCE);
    run(&mut doc, &mut forms, &mut page, r#"
        var form=document.getElementById('f'),field=document.getElementById('field'),check=document.getElementById('check'),mount=document.getElementById('mount');
        field.value='edited';check.checked=false;form.authorRecord=19;mount.appendChild(form);
        if(field.form!==form||check.form!==form||form.q!==field||field.value!=='edited'||check.checked||form.authorRecord!==19)throw 'moved native state';
        mount.removeChild(form);document.body.insertBefore(form,document.getElementById('anchor'));
        if(field.form!==form||field.value!=='edited'||check.checked)throw 'reconnected native state';
        form.reset();if(field.value!=='seed'||!check.checked)throw 'native reset after move';
        form.submit();
    "#);
    let owner = (0..doc.nodes.len()).find(|&node| doc.attr(node,"id")==Some("f")).unwrap();
    let current = crate::navigation::address("https://form-tree.test/source", &crate::navigation::Location::home()).unwrap();
    let target = forms.submit(&doc, owner, None, &current, &current).unwrap();
    assert!(format!("{target:?}").contains("q=seed"));
    assert!(format!("{target:?}").contains("choice=yes"));
}

#[test]
fn form_tree_replace_child_stages_both_native_subtrees() {
    let (mut doc, mut forms, mut page) = fixture(SOURCE);
    run(&mut doc, &mut forms, &mut page, r#"
        var form=document.getElementById('f'),field=document.getElementById('field'),mount=document.getElementById('mount');
        var replacement=document.createElement('form'),entry=document.createElement('input');entry.name='replacement';entry.value='new';replacement.appendChild(entry);
        if(document.body.replaceChild(replacement,form)!==form)throw 'replacement return';
        if(form.isConnected||field.isConnected||field.form!==form||!replacement.isConnected||entry.form!==replacement||entry.value!=='new')throw 'replacement native metadata';
        mount.appendChild(form);if(!field.isConnected||field.form!==form||field.value!=='seed')throw 'outgoing recovery';
    "#);
}

#[test]
fn form_tree_explicit_external_owner_and_duplicate_ids_remain_atomic_refusals() {
    let (mut doc, mut forms, mut page) = fixture("<html><body><form id=f></form><form id=f></form><input id=field form=f name=q value=seed><div id=mount></div></body></html>");
    run(&mut doc, &mut forms, &mut page, "var first=document.getElementsByTagName('form')[0],second=document.getElementsByTagName('form')[1],field=document.getElementById('field'),mount=document.getElementById('mount');var observer=new MutationObserver(function(){});observer.observe(document.body,{childList:true,subtree:true});");
    for source in ["mount.appendChild(first);", "document.body.removeChild(first);", "mount.appendChild(second);"] {
        page.begin_job();
        let before = format!("{:?}", doc.nodes);
        let owner = forms.controls.values().next().unwrap().owner;
        let commits = page.state.dom_commits;
        let error = page.runtime.execute(source, &mut Bridge { doc: &mut doc, forms: &mut forms, state: &mut page.state }).unwrap_err();
        assert!(error.contains("explicit form association"), "{error}");
        assert_eq!(format!("{:?}",doc.nodes), before);
        assert_eq!(forms.controls.values().next().unwrap().owner, owner);
        assert_eq!(page.state.dom_commits, commits);
        page.begin_job();
        run(&mut doc,&mut forms,&mut page,"if(field.form!==first||field.value!=='seed'||observer.takeRecords().length!==0)throw 'external owner rollback';");
    }
    run(&mut doc,&mut forms,&mut page,"var fresh=document.createElement('form');mount.appendChild(fresh);if(!fresh.isConnected||field.form!==first)throw 'unrelated recovery';");
}

#[test]
fn form_tree_keeps_foreign_and_unsupported_resource_descendants_guarded() {
    {
        let (mut doc,mut forms,mut page)=fixture(SOURCE);
        run(&mut doc,&mut forms,&mut page,"var blocked=document.createElementNS('urn:foreign','form');");
        let before=format!("{:?}",doc.nodes);
        let error=page.runtime.execute("document.getElementById('mount').appendChild(blocked);",&mut Bridge{doc:&mut doc,forms:&mut forms,state:&mut page.state}).unwrap_err();
        assert!(error.contains("DOM tree mutation"),"{error}");assert_eq!(format!("{:?}",doc.nodes),before);
    }
    for tag_name in ["object","fieldset","legend","video"] {
        let (mut doc,mut forms,mut page)=fixture(&format!("<html><body><form id=blocked><{tag_name}></{tag_name}></form><div id=mount></div></body></html>"));
        let before=format!("{:?}",doc.nodes);
        let error=page.runtime.execute("document.getElementById('mount').appendChild(document.getElementById('blocked'));",&mut Bridge{doc:&mut doc,forms:&mut forms,state:&mut page.state}).unwrap_err();
        assert!(error.contains("DOM tree mutation"),"{error}");assert_eq!(format!("{:?}",doc.nodes),before);
        page.begin_job();run(&mut doc,&mut forms,&mut page,"var fresh=document.createElement('form');document.getElementById('mount').appendChild(fresh);if(!fresh.isConnected)throw 'resource refusal recovery';");
    }
}

#[test]
fn form_tree_work_and_deadline_refusals_preserve_native_tree_and_recover() {
    for deadline in [false,true] {
        let (mut doc,mut forms,mut page)=fixture(SOURCE);
        run(&mut doc,&mut forms,&mut page,"var form=document.getElementById('f'),field=document.getElementById('field'),mount=document.getElementById('mount');field.value='edited';var observer=new MutationObserver(function(){});observer.observe(document.body,{childList:true,subtree:true});");
        page.state.rebuild(&doc).unwrap();page.begin_job();
        let before=format!("{:?}",doc.nodes);let retained=page.state.retained;let commits=page.state.dom_commits;
        if deadline {page.state.execution_deadline=Some(Instant::now());}else{page.state.host_work=0;}
        let error=page.runtime.execute("mount.appendChild(form);",&mut Bridge{doc:&mut doc,forms:&mut forms,state:&mut page.state}).unwrap_err();
        assert!(error.contains("work")||error.contains("time"),"{error}");
        assert_eq!(format!("{:?}",doc.nodes),before);assert_eq!(page.state.retained,retained);assert_eq!(page.state.dom_commits,commits);
        page.state.execution_deadline=None;page.begin_job();
        run(&mut doc,&mut forms,&mut page,"if(field.form!==form||field.value!=='edited'||observer.takeRecords().length!==0)throw 'form admission rollback';mount.appendChild(form);if(form.parentNode!==mount||field.form!==form||field.value!=='edited')throw 'funded recovery';");
    }
}
