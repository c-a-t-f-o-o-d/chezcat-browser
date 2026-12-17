//! Native single-select OPTION relocation preserves identity and refuses atomically.
use super::*;

fn fixture(markup: &str) -> (Document, Forms, Page) {
    let mut doc=crate::html::parse(&format!("<!doctype html><html><body><form id=f><input id=neighbor value=seed>{markup}</form></body></html>"));
    doc.scripting_enabled=true;
    let mut forms=Forms::new(&doc);let mut page=Page::for_test();
    assert_eq!(page.start(&mut doc,&mut forms,&[]).errors,0);
    (doc,forms,page)
}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,script:&str) {
    assert_eq!(p.console_eval(d,f,script).errors,0,"{script}\n{}",p.report());
}
fn id(d:&Document,name:&str)->usize {(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(name)).unwrap()}
const SELECT:&str="<select id=s name=choice>\n<option id=a value=a>Alpha</option><!--anchor--><option id=b value=b selected>Beta</option><option id=c value=c>Gamma</option>\n</select>";
const SETUP:&str="var s=document.getElementById('s'),a=document.getElementById('a'),b=document.getElementById('b'),c=document.getElementById('c'),options=s.options,selected=s.selectedOptions;";

#[test]
fn option_move_preserves_selected_identity_live_views_and_default_reset() {
    for operation in ["s.appendChild(b)","s.insertBefore(b,null)","s.insertBefore(b,a)"] {
        let(mut d,mut f,mut p)=fixture(SELECT);
        run(&mut d,&mut f,&mut p,SETUP);
        run(&mut d,&mut f,&mut p,&format!("if({operation}!==b||s.value!=='b'||options!==s.options||selected!==s.selectedOptions||selected.length!==1||selected[0]!==b||b.parentNode!==s||!b.isConnected||!b.selected||!b.defaultSelected||!b.hasAttribute('selected')||document.getElementById('neighbor').value!=='seed')throw 'relocation identity';"));
        let s=id(&d,"s");let b=id(&d,"b");let state=f.controls[&s].select.as_ref().unwrap();
        let at=if operation=="s.insertBefore(b,a)"{0}else{2};
        assert_eq!(state.selected,Some(at));assert_eq!(state.options[at].node,b);
        assert_eq!(f.controls[&s].caption,"Beta");assert_eq!(f.controls[&s].owner,Some(id(&d,"f")));
        run(&mut d,&mut f,&mut p,"s.value='a';document.getElementById('f').reset();if(s.value!=='b'||selected[0]!==b)throw 'authored reset';");
    }
}

#[test]
fn option_move_keeps_dirty_selection_and_explicit_empty_selection() {
    let(mut d,mut f,mut p)=fixture(SELECT);run(&mut d,&mut f,&mut p,SETUP);
    run(&mut d,&mut f,&mut p,"a.selected=true;var old=a.selected;s.appendChild(a);if(!old||s.value!=='a'||s.selectedIndex!==2||selected[0]!==a||b.defaultSelected!==true||b.selected)throw 'dirty identity';");
    let s=id(&d,"s");assert!(f.controls[&s].select.as_ref().unwrap().options[2].dirty_selected);
    run(&mut d,&mut f,&mut p,"s.selectedIndex=-1;s.insertBefore(a,b);if(s.selectedIndex!==-1||s.value!==''||selected.length!==0||a.selected||b.selected)throw 'empty selection';document.getElementById('f').reset();if(s.value!=='b'||selected[0]!==b)throw 'reset after empty';");
}

#[test]
fn option_move_created_detached_native_select_uses_comment_reference_and_self_noop() {
    let(mut d,mut f,mut p)=fixture("");
    run(&mut d,&mut f,&mut p,"var s=document.createElement('select'),a=document.createElement('option'),b=document.createElement('option');a.value='a';b.value='b';s.appendChild(a);s.appendChild(b);b.selected=true;var selected=s.selectedOptions,opts=s.options;s.insertBefore(b,a);if(s.firstChild!==b||s.value!=='b'||s.selectedIndex!==0||s.isConnected||b.isConnected||selected[0]!==b||selected!==s.selectedOptions||opts[0]!==b)throw 'detached relocation';var watch=new MutationObserver(function(){});watch.observe(s,{childList:true});if(s.insertBefore(b,b)!==b||watch.takeRecords().length)throw 'self noop';document.getElementById('f').appendChild(s);if(!s.isConnected||!b.isConnected||s.form!==document.getElementById('f')||s.value!=='b')throw 'whole connection';");
    let(mut d,mut f,mut p)=fixture(SELECT);run(&mut d,&mut f,&mut p,SETUP);
    run(&mut d,&mut f,&mut p,"var comment=s.childNodes[2];if(comment.nodeType!==8)throw 'original comment';s.insertBefore(c,comment);if(s.childNodes[2]!==c||c.nextSibling!==comment||s.value!=='b'||s.selectedIndex!==2)throw 'comment reference';");
}

#[test]
fn option_move_uses_existing_observers_ranges_and_silent_script_selection() {
    let(mut d,mut f,mut p)=fixture(SELECT);run(&mut d,&mut f,&mut p,SETUP);
    run(&mut d,&mut f,&mut p,"var events=0;s.addEventListener('input',function(){events++;});s.addEventListener('change',function(){events++;});var watch=new MutationObserver(function(){});watch.observe(s,{childList:true,subtree:true});var range=document.createRange();range.selectNodeContents(b);s.appendChild(b);var records=watch.takeRecords();if(records.length!==2||records[0].target!==s||records[0].removedNodes[0]!==b||records[1].target!==s||records[1].addedNodes[0]!==b||events||range.startContainer!==s||range.endContainer!==s||range.startOffset!==3||range.endOffset!==3||s.selectedIndex!==2)throw 'native move hooks';");
    assert!(!p.has_navigation_request());assert!(p.take_dynamic_scripts().is_empty());assert!(p.take_dynamic_stylesheets().is_empty());
    let(a,b,c)=p.take_image_changes();assert!(a.is_empty()&&b.is_empty()&&c.is_empty());
}

#[test]
fn option_move_cross_parent_multiple_and_group_guards_preserve_state() {
    for (markup,script) in [
        (format!("{SELECT}<select id=other multiple><option value=x>X</option></select>"),"document.getElementById('other').appendChild(b);"),
        (SELECT.replace("id=s name=choice","id=s name=choice multiple"),"s.appendChild(b);"),
        (SELECT.replace("id=s name=choice","id=s name=choice size=3"),"s.appendChild(b);"),
        (format!("{SELECT}<select id=other multiple><optgroup id=foreign><option value=x>X</option></optgroup></select>"),"document.getElementById('foreign').appendChild(b);")
    ] {
        let(mut d,mut f,mut p)=fixture(&markup);run(&mut d,&mut f,&mut p,"var s=document.getElementById('s'),a=document.getElementById('a'),b=document.getElementById('b'),c=document.getElementById('c');");
        let before=format!("{:?}",d.nodes);let controls=native_snapshot(&f);let commits=p.state.dom_commits;p.begin_job();
        assert!(p.runtime.execute(script,&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).is_err());
        assert_eq!(format!("{:?}",d.nodes),before);assert_eq!(native_snapshot(&f),controls);assert_eq!(p.state.dom_commits,commits);
    }
}

#[test]
fn option_move_budget_refusals_do_not_publish_tree_native_state_or_observers() {
    for mode in 0..4 {
        let(mut d,mut f,mut p)=fixture(SELECT);run(&mut d,&mut f,&mut p,SETUP);
        run(&mut d,&mut f,&mut p,"var watch=new MutationObserver(function(){});watch.observe(s,{childList:true,subtree:true});");
        let before=format!("{:?}",d.nodes);let controls=native_snapshot(&f);let prior=(p.state.retained,p.state.dom_commits);let limit=p.state.retained_limit;p.begin_job();
        match mode{0=>p.state.host_work=0,1=>p.state.copy_work=0,2=>p.state.retained_limit=p.state.retained,_=>p.state.execution_deadline=Some(Instant::now())}
        assert!(p.runtime.execute("s.appendChild(b);",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).is_err(),"mode {mode}");
        assert_eq!(format!("{:?}",d.nodes),before);assert_eq!(native_snapshot(&f),controls);assert_eq!((p.state.retained,p.state.dom_commits),prior);
        p.state.retained_limit=limit;p.state.execution_deadline=None;p.begin_job();
        run(&mut d,&mut f,&mut p,"if(watch.takeRecords().length||s.selectedIndex!==1)throw 'refusal silence';s.appendChild(b);if(s.value!=='b'||s.selectedIndex!==2||selected[0]!==b)throw 'funded recovery';");
    }
}

#[test]
fn option_move_at_native_capacity_neither_duplicates_choices_nor_admits_other_permutations() {
    let markup=format!("<select id=s>{}</select>","<option value=x>X</option><!--anchor-->".repeat(forms::MAX_SELECT_OPTIONS));
    let mut d=crate::html::parse(&format!("<!doctype html><body>{markup}</body>"));d.scripting_enabled=true;
    let mut f=Forms::new(&d);let mut p=Page::new();assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);
    let s=id(&d,"s");let child=d.nodes[s].children[0];
    let mut bridge=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state};
    let plan=bridge.prepare_select_option_change(s,child,"appendChild",None).unwrap().unwrap();
    assert_eq!(plan.additions[&s].select.as_ref().unwrap().options.len(),forms::MAX_SELECT_OPTIONS);
    assert_eq!(bridge.doc.nodes[s].children[0],child);
    let mut bad=bridge.doc.nodes[s].children.clone();bad.rotate_left(2);bad.swap(2,4);
    assert!(bridge.forms.prepare_select_option_change(bridge.doc,s,child,&bad).is_err());
    let mut duplicate=bridge.doc.nodes[s].children.clone();duplicate[2]=child;
    assert!(bridge.forms.prepare_select_option_change(bridge.doc,s,child,&duplicate).is_err());
}

fn native_snapshot(forms:&Forms)->String {
    let rows:Vec<_>=forms.controls.iter().map(|(&node,c)|(node,c.value.text(),c.caption.clone(),c.owner,c.disabled,c.dirty_value,
        c.select.as_ref().map(|s|(s.selected,s.options.iter().map(|o|(o.node,o.dirty_selected,o.default_selected,o.disabled)).collect::<Vec<_>>())))).collect();
    format!("{rows:?}")
}
