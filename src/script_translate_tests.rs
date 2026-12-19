//! Original translation controls over genuine style declarations and geometry.
use super::*;

fn id(doc: &Document, name: &str) -> usize {
    (0..doc.nodes.len())
        .find(|&node| doc.attr(node, "id") == Some(name))
        .unwrap()
}
fn fixture() -> (Document, Forms, Page) {
    let mut doc = crate::html::parse(concat!(
        "<!doctype html><html><head><title>Original translation</title><link id=sheet rel=stylesheet href=theme.css></head><body>",
        "<div id=parent><div id=target style='color:#123456'></div></div>",
        "<div id=control></div><form id=form><input id=neighbor name=neighbor value=original></form></body></html>"
    ));
    doc.scripting_enabled = true;
    let sheets = HashMap::from([(id(&doc, "sheet"), concat!(
        "body{margin:0}#parent{position:relative;width:300px;height:160px}",
        "#target{position:absolute;left:40px;top:30px;width:80px;height:40px;padding:4px 8px;border:2px solid #112233;transform:translateX(5px)}",
        "#target.shifted{transform:translate(31px,17px)!important}",
        "#control{position:absolute;left:220px;top:20px;width:40px;height:20px}",
        ".fresh{width:10px;height:10px}"
    ).to_owned())]);
    let mut forms = Forms::new(&doc);
    let mut page = Page::for_test();
    let location = crate::navigation::address(
        "https://translate.test/original",
        &crate::navigation::Location::home(),
    )
    .unwrap();
    page.set_location(&location);
    page.set_resource_base(&location);
    page.set_stylesheet_sources(&doc, &sheets);
    page.set_geometry(crate::script_geometry::Geometry::new(
        800,
        600,
        1.0,
        &sheets,
        HashMap::new(),
        &crate::fonts::Book::empty(),
    ));
    assert_eq!(
        page.start(&mut doc, &mut forms, &[]).errors,
        0,
        "{}",
        page.report()
    );
    let neighbor = id(&doc, "neighbor");
    forms.script_set_value(neighbor, "edited neighbor").unwrap();
    let editor = &mut forms.controls.get_mut(&neighbor).unwrap().value;
    editor.cursor = 5;
    editor.anchor = 2;
    editor.offset = 1;
    (doc, forms, page)
}
fn kept(doc: &Document, forms: &Forms, page: &mut Page) {
    let node = id(doc, "neighbor");
    let c = &forms.controls[&node];
    assert_eq!(
        (
            c.value.text(),
            c.value.cursor,
            c.value.anchor,
            c.value.offset,
            c.dirty_value,
            c.owner
        ),
        (
            "edited neighbor".into(),
            5,
            2,
            1,
            true,
            Some(id(doc, "form"))
        )
    );
    assert_eq!(forms.text_default_value(node).unwrap(), "original");
    assert_eq!(doc.attr(node, "value"), Some("original"));
    assert!(!page.has_navigation_request());
    assert!(page.take_dynamic_scripts().is_empty());
    assert!(page.take_dynamic_stylesheets().is_empty());
    let (added, removed, changed) = page.take_image_changes();
    assert!(added.is_empty() && removed.is_empty() && changed.is_empty());
}
fn run(doc: &mut Document, forms: &mut Forms, page: &mut Page, source: &str) {
    let outcome = page.console_eval(doc, forms, source);
    assert_eq!(outcome.errors, 0, "{source}\n{}", page.report());
    kept(doc, forms, page);
}

#[test]
fn translate_style_object_assign_domstring_declaration_methods_and_raw_priority() {
    let (mut doc, mut forms, mut page) = fixture();
    run(
        &mut doc,
        &mut forms,
        &mut page,
        r#"
var target=document.getElementById('target'),style=target.style,attr=target.getAttributeNode('style'),conversions=0;
var bare=document.createElement('div');bare.style.transform=null;
if(bare.style.removeProperty('transform')!==''||bare.hasAttribute('style'))throw 'absent removal created an attribute';
var inline=document.createElement('span');document.body.appendChild(inline);inline.style.transform='translateX(0.1px)';
if(getComputedStyle(inline).transform!=='matrix(1, 0, 0, 1, 0.1, 0)')throw 'absolute computed translation needs no painted reference box';
Object.assign(style,{transform:{toString:function(){conversions++;return 'TrAnSlAtE(+1.5PX,-2E1px)';}}});
if(conversions!==1||style.transform!=='translate(1.5px, -20px)'||style.getPropertyValue('TRANSFORM')!==style.transform)throw 'real Object.assign must perform one DOMString conversion and typed serialization';
if(target.getAttributeNode('style')!==attr||attr.ownerElement!==target||attr.value!==target.getAttribute('style'))throw 'style Attr identity lost';
var order='',key={toString:function(){order+='k';return 'TRANSFORM';}},value={toString:function(){order+='v';return 'translate(11px, 13px)';}},priority={toString:function(){order+='p';return 'IMPORTANT';}};
style.setProperty(key,value,priority);
if(order!=='kvp'||style.transform!=='translate(11px, 13px)'||target.getAttribute('style').indexOf('transform:translate(11px, 13px) !important;')<0)throw 'declaration DOMString conversion order or raw priority';
var before=target.getAttribute('style'),marker={},caught=0;
try{style.setProperty(key,{toString:function(){order+='!';throw marker;}},priority);}catch(e){if(e!==marker)throw e;caught++;}
if(caught!==1||order!=='kvpk!'||target.getAttribute('style')!==before)throw 'abrupt value conversion must skip priority and preserve declaration';
try{style.transform={toString:function(){conversions++;throw marker;}};}catch(e){if(e!==marker)throw e;caught++;}
if(caught!==2||conversions!==2||target.getAttribute('style')!==before)throw 'direct setter abrupt conversion';
try{style.transform=Symbol('not a CSS value');throw 'Symbol value accepted';}catch(e){if(!(e instanceof TypeError))throw e;}
if(target.getAttribute('style')!==before)throw 'Symbol changed author style';
var removed=style.removeProperty({toString:function(){order+='r';return 'TRANSFORM';}});
if(order!=='kvpk!r'||removed!=='translate(11px, 13px)'||style.transform!=='')throw 'converted removal and returned specified value';
target.setAttribute('style','color:#123456;transform:translateX(7px) !important;transform:translateY(9px)');
before=target.getAttribute('style');
if(style.transform!=='translateX(7px)'||style.getPropertyValue('transform')!==style.transform||target.getAttribute('style')!==before)throw 'important specified winner must not rewrite raw duplicates';
style.color='#654321';
if(style.transform!=='translateX(7px)'||target.getAttribute('style').indexOf('transform:translateX(7px) !important;')<0)throw 'unrelated property update lost raw important declaration';
style.setProperty('transform','translateY(12px)','important');before=target.getAttribute('style');
style.setProperty('transform','translateX(99px)','urgent');
if(target.getAttribute('style')!==before||style.transform!=='translateY(12px)')throw 'invalid priority must be a no-op';
style.setProperty('transform','','urgent');
if(style.transform!==''||getComputedStyle(target).transform!=='matrix(1, 0, 0, 1, 5, 0)')throw 'empty value removes regardless of priority and exposes real sheet';
"#,
    );
}

#[test]
fn translate_style_invalid_css_is_noop_and_unsupported_values_refuse_atomically() {
    let (mut doc, mut forms, mut page) = fixture();
    run(
        &mut doc,
        &mut forms,
        &mut page,
        r#"
var target=document.getElementById('target'),style=target.style;
style.transform='translate(7px, 9px)';var raw=target.getAttribute('style');
for(var bad of ['banana','translate()','translate(1)','translate(1px,)','translate(1.px)','translate(1px 2px)']){
 style.transform=bad;style.setProperty('transform',bad,'important');
 if(style.transform!=='translate(7px, 9px)'||target.getAttribute('style')!==raw)throw 'invalid CSS changed declaration';
}
style.transform=undefined;
if(target.getAttribute('style')!==raw)throw 'undefined DOMString must be ignored as invalid CSS';
"#,
    );
    let target = id(&doc, "target");
    let raw = doc.attr(target, "style").unwrap().to_owned();
    let commits = page.dom_commit_generation();
    for operation in [
        "style.transform='rotateX(10deg)';",
        "style.setProperty('transform','scale(2)');",
        "Object.assign(style,{transform:'translate3d(1px,2px,3px)'});",
        "style.transform='translate(10001px)';",
    ] {
        let source = format!("var caught=false,finished=false,after=false;try{{{operation}}}catch(e){{caught=true;}}finally{{finished=true;}}after=true;");
        let outcome = page.console_eval(&mut doc, &mut forms, &source);
        assert_eq!(outcome.errors, 1, "{operation}\n{}", page.report());
        assert!(
            page.runtime.invocation_failed_fatally(),
            "Capability refusal must remain fatal"
        );
        assert_eq!(doc.attr(target, "style"), Some(raw.as_str()));
        assert_eq!(page.dom_commit_generation(), commits);
        kept(&doc, &forms, &mut page);
        run(&mut doc, &mut forms, &mut page,
            "if(caught||finished||after||style.transform!=='translate(7px, 9px)')throw 'unsupported value escaped refusal or damaged next job';");
    }
}

#[test]
fn translate_style_live_computed_matrix_percent_reference_box_and_real_geometry() {
    let (mut doc, mut forms, mut page) = fixture();
    run(
        &mut doc,
        &mut forms,
        &mut page,
        r#"
var target=document.getElementById('target'),saved=getComputedStyle(target),read=saved.getPropertyValue;
if(saved.transform!=='matrix(1, 0, 0, 1, 5, 0)'||read.call(saved,'TRANSFORM')!==saved.transform)throw 'initial external translation matrix';
target.style.transform='translate(25%, -50%)';
var r=target.getBoundingClientRect();
if(target.clientWidth!==96||target.clientHeight!==48||r.width!==100||r.height!==52||r.x!==65||r.y!==4)throw 'percent translation must use actual border reference box';
if(target.style.transform!=='translate(25%, -50%)'||saved.transform!=='matrix(1, 0, 0, 1, 25, -26)')throw 'specified percent versus resolved live matrix';
target.style.width='180px';r=target.getBoundingClientRect();
if(r.width!==200||r.x!==90||saved.transform!=='matrix(1, 0, 0, 1, 50, -26)')throw 'retained computed declaration ignored width mutation';
target.style.height='80px';r=target.getBoundingClientRect();
if(r.height!==92||r.y!==-16||saved.transform!=='matrix(1, 0, 0, 1, 50, -46)')throw 'retained computed declaration ignored height mutation';
target.className='shifted';r=target.getBoundingClientRect();
if(saved.transform!=='matrix(1, 0, 0, 1, 31, 17)'||r.x!==71||r.y!==47)throw 'actual important stylesheet winner missing';
target.style.setProperty('transform','translateX(2px)','important');
if(saved.transform!=='matrix(1, 0, 0, 1, 2, 0)')throw 'inline important priority lost';
if(target.style.removeProperty('transform')!=='translateX(2px)'||saved.transform!=='matrix(1, 0, 0, 1, 31, 17)')throw 'removal failed to expose live sheet';
target.className='';
if(saved.transform!=='matrix(1, 0, 0, 1, 5, 0)'||getComputedStyle(document.getElementById('control')).transform!=='none')throw 'unaffected identity or stylesheet restoration';
try{saved.setProperty('transform','none');throw 'computed declaration changed';}catch(e){if(e.name!=='NoModificationAllowedError')throw e;}
try{saved.removeProperty('transform');throw 'computed declaration removed';}catch(e){if(e.name!=='NoModificationAllowedError')throw e;}
"#,
    );
}

#[test]
fn translate_style_detached_retained_declaration_reconnect_and_nullable_removal() {
    let (mut doc, mut forms, mut page) = fixture();
    run(
        &mut doc,
        &mut forms,
        &mut page,
        r#"
var target=document.getElementById('target'),parent=target.parentNode,style=target.style,saved=getComputedStyle(target);
style.transform='translate(9px, 12px)';parent.removeChild(target);
if(style.transform!=='translate(9px, 12px)'||saved.transform!==''||saved.getPropertyValue('TRANSFORM')!==''||target.ownerDocument!==document)throw 'detached raw style or empty computed declaration';
style.transform='translateX(4px)';parent.appendChild(target);
if(saved.transform!=='matrix(1, 0, 0, 1, 4, 0)'||target.getBoundingClientRect().x!==44)throw 'retained style and computed declaration did not reconnect';
style.transform=null;
if(style.transform!==''||saved.transform!=='matrix(1, 0, 0, 1, 5, 0)')throw 'LegacyNullToEmptyString direct removal';
style.transform='translateY(3px)';style.setProperty('transform',null,'urgent');
if(style.transform!==''||saved.transform!=='matrix(1, 0, 0, 1, 5, 0)')throw 'nullable declaration removal must precede priority validation';
var fresh=document.createElement('div');fresh.className='fresh';fresh.style.transform='translateX(6px)';var detached=getComputedStyle(fresh);
if(fresh.style.transform!=='translateX(6px)'||detached.transform!=='')throw 'fresh detached native style';
parent.appendChild(fresh);
if(detached.transform!=='matrix(1, 0, 0, 1, 6, 0)')throw 'fresh connected real style';
if(fresh.style.removeProperty('TRANSFORM')!=='translateX(6px)'||detached.transform!=='none')throw 'fresh removal did not return specified value';
"#,
    );
}

#[test]
fn translate_style_budgets_refuse_before_publication_and_cached_reads_do_not_refill() {
    for copy_limit in [false, true] {
        let (mut doc, mut forms, mut page) = fixture();
        let target = id(&doc, "target");
        let raw = doc.attr(target, "style").unwrap().to_owned();
        let commits = page.dom_commit_generation();
        {
            let mut bridge = Bridge {
                doc: &mut doc,
                forms: &mut forms,
                state: &mut page.state,
            };
            if copy_limit {
                bridge.state.copy_work = 0;
            } else {
                bridge.state.host_work = 0;
            }
            for _ in 0..2 {
                let error = bridge
                    .set_style(target, "transform", "translate(11px, 13px)", "")
                    .unwrap_err();
                assert!(
                    error.contains(if copy_limit {
                        "string work limit"
                    } else {
                        "DOM work limit"
                    }),
                    "{error}"
                );
                assert_eq!(bridge.doc.attr(target, "style"), Some(raw.as_str()));
                assert_eq!(bridge.state.dom_commits, commits);
                assert_eq!(
                    if copy_limit {
                        bridge.state.copy_work
                    } else {
                        bridge.state.host_work
                    },
                    0
                );
            }
        }
        run(&mut doc, &mut forms, &mut page,
            "var target=document.getElementById('target');Object.assign(target.style,{transform:'translate(11px, 13px)'});if(getComputedStyle(target).transform!=='matrix(1, 0, 0, 1, 11, 13)')throw 'real new-job recovery';");
        let commits = page.dom_commit_generation();
        {
            let mut bridge = Bridge {
                doc: &mut doc,
                forms: &mut forms,
                state: &mut page.state,
            };
            let Value::Host(handle) = bridge
                .create_computed_style(&[Value::Host(node_handle(target))])
                .unwrap()
            else {
                panic!("genuine computed declaration");
            };
            assert!(
                matches!(bridge.get(handle, "transform").unwrap(), Value::String(value) if value == "matrix(1, 0, 0, 1, 11, 13)")
            );
            bridge.state.copy_work = 0;
            assert!(bridge.get(handle, "transform").is_err());
            assert!(bridge.get(handle, "transform").is_err());
            assert_eq!(bridge.state.copy_work, 0);
            assert_eq!(bridge.state.dom_commits, commits);
        }
        run(&mut doc, &mut forms, &mut page,
            "if(getComputedStyle(target).transform!=='matrix(1, 0, 0, 1, 11, 13)')throw 'cached read refusal poisoned next job';");
    }
}


#[test]
fn translation_matrices_genuine_computed_cssom_roundtrip_and_declaration_paths() {
    let(mut doc,mut forms,mut page)=fixture();
    run(&mut doc,&mut forms,&mut page,r#"
var target=document.getElementById('target'),s=target.style,attr=target.getAttributeNode('style');
s.transform='translate(11px,13px)';var saved=getComputedStyle(target).transform;
if(saved!=='matrix(1, 0, 0, 1, 11, 13)')throw 'real computed matrix producer';
s.transform='none';s.transform=saved;
if(s.transform!==saved||getComputedStyle(target).transform!==saved)throw 'computed matrix restoration';
s.setProperty('transform','MaTrIx(1,0,0,1,20,30)','important');
if(s.transform!=='matrix(1, 0, 0, 1, 20, 30)'||s.getPropertyPriority('transform')!=='important')throw 'matrix method normalization or priority';
Object.assign(s,{transform:'matrix3d(1,0,0,0,0,1,0,0,0,0,1,0,10,20,0,1) translate(1px,2px)'});
if(getComputedStyle(target).transform!=='matrix(1, 0, 0, 1, 11, 22)')throw 'matrix3d list actual composition';
s.cssText='color:red;transform:matrix(1,0,0,1,4,5)';
if(s.transform!=='matrix(1, 0, 0, 1, 4, 5)'||getComputedStyle(target).transform!==s.transform)throw 'matrix cssText path';
if(target.getAttributeNode('style')!==attr||attr.ownerElement!==target)throw 'native style ownership';
"#);
    kept(&doc,&forms,&mut page);
}


#[test]
fn individual_translate_genuine_cssom_independent_properties_and_atomic_recovery() {
    let(mut doc,mut forms,mut page)=fixture();
    run(&mut doc,&mut forms,&mut page,r#"
var target=document.getElementById('target'),s=target.style,attr=target.getAttributeNode('style');
s.translate='25% 50%';
if(s.translate!=='25% 50%'||getComputedStyle(target).translate!=='25% 50%')throw 'individual specified/computed translate';
if(getComputedStyle(target).transform!=='matrix(1, 0, 0, 1, 5, 0)')throw 'translate polluted transform readback';
var r=target.getBoundingClientRect();if(r.x!==70||r.y!==56)throw 'individual border reference composition';
s.setProperty('translate','+12PX 0px 0em','important');
if(s.translate!=='12px'||s.getPropertyPriority('translate')!=='important')throw 'individual normalization or priority';
s.translate='12px, 3px';if(s.translate!=='12px')throw 'invalid assignment changed translate';
// Unsupported host refusals are checked in a separate native job below.
Object.assign(s,{translate:'2em 10%'});
if(getComputedStyle(target).translate!=='32px 10%')throw 'individual computed font/percentage';
if(s.removeProperty('translate')!=='2em 10%'||getComputedStyle(target).translate!=='none')throw 'individual removal';
s.cssText='color:red;translate:4px 5px;transform:translateX(7px)';
if(s.getPropertyValue('translate')!=='4px 5px'||getComputedStyle(target).transform!=='matrix(1, 0, 0, 1, 7, 0)')throw 'individual cssText path';
if(target.getAttributeNode('style')!==attr||attr.ownerElement!==target)throw 'native style ownership';
"#);
    let denied=page.console_eval(&mut doc,&mut forms,"target.style.translate='12px 3px 1px';");
    assert_eq!(denied.errors,1,"nonzero z must preserve the existing fatal host refusal");
    run(&mut doc,&mut forms,&mut page,"if(target.style.translate!=='4px 5px')throw 'unsupported z changed prior declaration';");
    kept(&doc,&forms,&mut page);
}


#[test]
fn individual_translate_whole_style_atomic_refusal_budget_and_percentage_transform_readback() {
    let (mut doc,mut forms,mut page)=fixture();
    run(&mut doc,&mut forms,&mut page,"var target=document.getElementById('target');target.style.cssText='translate:25% 50%;transform:translate(10%,20%)';if(getComputedStyle(target).translate!=='25% 50%'||getComputedStyle(target).transform!=='matrix(1, 0, 0, 1, 10, 10.4)')throw 'separate percentage readback';var r=target.getBoundingClientRect();if(r.x!==75||Math.abs(r.y-66.4)>0.001)throw 'percentage visual composition';");
    let target=id(&doc,"target");let raw=doc.attr(target,"style").unwrap().to_owned();let commits=page.dom_commit_generation();
    let result=page.console_eval(&mut doc,&mut forms,"target.style.cssText='color:blue;translate:4px 5px 1px';");
    assert_eq!(result.errors,1);assert_eq!(doc.attr(target,"style"),Some(raw.as_str()));assert_eq!(page.dom_commit_generation(),commits);
    run(&mut doc,&mut forms,&mut page,"if(getComputedStyle(target).translate!=='25% 50%')throw 'whole style refusal recovery';");
    for copies in [false,true] {
        page.begin_job();let commits=page.dom_commit_generation();
        let mut bridge=Bridge{doc:&mut doc,forms:&mut forms,state:&mut page.state};
        if copies {bridge.state.copy_work=0;}else{bridge.state.host_work=0;}
        for _ in 0..2 {
            assert!(bridge.set_style(target,"translate","11px 13px","").is_err());
            assert_eq!(bridge.doc.attr(target,"style"),Some(raw.as_str()));assert_eq!(bridge.state.dom_commits,commits);
            assert_eq!(if copies{bridge.state.copy_work}else{bridge.state.host_work},0);
        }
    }
    run(&mut doc,&mut forms,&mut page,"target.style.translate='7px';if(getComputedStyle(target).translate!=='7px')throw 'individual new job recovery';");
    kept(&doc,&forms,&mut page);
}


#[test]
fn calculated_translate_genuine_cssom_computed_geometry_and_native_ownership() {
    let(mut doc,mut forms,mut page)=fixture();
    run(&mut doc,&mut forms,&mut page,r#"
var target=document.getElementById('target'),s=target.style,attr=target.getAttributeNode('style');
s.transform='translate(calc(25% + 10px), calc(50% - 5px))';
s.translate='calc(5% + 10px) calc(5px + 0%)';
if(getComputedStyle(target).transform!=='matrix(1, 0, 0, 1, 35, 21)')throw 'calculated own transform';
var translated=getComputedStyle(target).translate;
if(translated.indexOf('%')<0||translated.indexOf('em')>=0)throw 'computed mixed percentage retained';
var r=target.getBoundingClientRect();if(r.x!==90||r.y!==56)throw 'calculated own reference composition';
s.setProperty('transform','translateX(calc(2 * (10px + 5%))) translateY(calc(2em - 4px))','important');
if(getComputedStyle(target).transform!=='matrix(1, 0, 0, 1, 30, 28)'||s.getPropertyPriority('transform')!=='important')throw 'calculated list and font';
s.cssText='translate:calc(10px + 5%) 5px;transform:translate(calc(25% + 10px),calc(50% - 5px));color:red';
if(getComputedStyle(target).transform!=='matrix(1, 0, 0, 1, 35, 21)')throw 'calculated whole style';
if(target.getAttributeNode('style')!==attr||attr.ownerElement!==target)throw 'calculated native attribute ownership';
"#);
    kept(&doc,&forms,&mut page);
}


#[test]
fn calculated_translate_atomic_refusal_prepaid_budgets_and_job_recovery() {
    let (mut doc,mut forms,mut page)=fixture();
    run(&mut doc,&mut forms,&mut page,"var target=document.getElementById('target');target.style.cssText='color:red;translate:calc(5% + 10px) calc(2em - 4px);transform:translate(calc(25% + 10px),calc(50% - 5px))';if(getComputedStyle(target).translate!=='calc(5% + 10px) 28px')throw 'calculated computed values';");
    let target=id(&doc,"target");let raw=doc.attr(target,"style").unwrap().to_owned();
    for source in [
        "target.style.cssText='color:blue;translate:calc(1vmin + 2px)'",
        "target.style.translate='1px 2px calc(0px)'",
        "target.style.transform='translate(calc(2px / 0))'",
    ] {
        let commits=page.dom_commit_generation();
        let result=page.console_eval(&mut doc,&mut forms,source);
        assert_eq!(result.errors,1);assert_eq!(doc.attr(target,"style"),Some(raw.as_str()));
        assert_eq!(page.dom_commit_generation(),commits);
        run(&mut doc,&mut forms,&mut page,"if(getComputedStyle(target).translate!=='calc(5% + 10px) 28px')throw 'calculated refusal changed state';");
    }
    for copies in [false,true] {
        page.begin_job();let commits=page.dom_commit_generation();
        let mut bridge=Bridge{doc:&mut doc,forms:&mut forms,state:&mut page.state};
        if copies {bridge.state.copy_work=0;} else {bridge.state.host_work=0;}
        for _ in 0..2 {
            assert!(bridge.set_style(target,"translate","calc(10px + 5%) calc(4px + 2%)","").is_err());
            assert_eq!(bridge.doc.attr(target,"style"),Some(raw.as_str()));
            assert_eq!(bridge.state.dom_commits,commits);
            assert_eq!(if copies {bridge.state.copy_work} else {bridge.state.host_work},0);
        }
    }
    run(&mut doc,&mut forms,&mut page,"target.style.translate='calc(20px + 0%)';if(getComputedStyle(target).translate!=='calc(0% + 20px)')throw 'calculated new job recovery';");
    kept(&doc,&forms,&mut page);
}


#[test]
fn viewport_translate_genuine_cssom_computed_geometry_and_native_ownership() {
    let(mut doc,mut forms,mut page)=fixture();
    run(&mut doc,&mut forms,&mut page,r#"
var target=document.getElementById('target'),s=target.style,attr=target.getAttributeNode('style');
s.transform='translate(calc(5vw + 5%),calc(5vh - 4px))';s.translate='5vw 5vh';
if(getComputedStyle(target).transform!=='matrix(1, 0, 0, 1, 45, 26)')throw 'viewport computed list';
if(getComputedStyle(target).translate!=='40px 30px')throw 'viewport computed individual';
var r=target.getBoundingClientRect();if(r.x!==125||r.y!==86)throw 'viewport actual geometry';
s.setProperty('translate','-5vw 5vh','important');
if(getComputedStyle(target).translate!=='-40px 30px'||s.getPropertyPriority('translate')!=='important')throw 'signed viewport lengths';
if(target.getAttributeNode('style')!==attr||attr.ownerElement!==target)throw 'viewport native attribute ownership';
"#);
    kept(&doc,&forms,&mut page);
}


#[test]
fn zero_z_translate_genuine_cssom_computed_geometry_and_native_ownership() {
    let(mut doc,mut forms,mut page)=fixture();
    run(&mut doc,&mut forms,&mut page,r#"
var target=document.getElementById('target'),s=target.style,attr=target.getAttributeNode('style');
s.transform='translateZ(-0e5px) translate(calc(5vw + 5%),calc(5vh - 4px))';s.translate='5vw 5vh';
if(s.transform.indexOf('translateZ(0px)')!==0)throw 'specified zero-Z function';
if(getComputedStyle(target).transform!=='matrix(1, 0, 0, 1, 45, 26)')throw 'viewport computed list';
if(getComputedStyle(target).translate!=='40px 30px')throw 'viewport computed individual';
var r=target.getBoundingClientRect();if(r.x!==125||r.y!==86)throw 'viewport actual geometry';
s.setProperty('translate','-5vw 5vh','important');
if(getComputedStyle(target).translate!=='-40px 30px'||s.getPropertyPriority('translate')!=='important')throw 'signed viewport lengths';
if(target.getAttributeNode('style')!==attr||attr.ownerElement!==target)throw 'viewport native attribute ownership';
"#);
    kept(&doc,&forms,&mut page);
}


#[test]
fn zero_z_translate_native_underflow_refusal_atomicity_and_job_recovery() {
    let(mut doc,mut forms,mut page)=fixture();
    run(&mut doc,&mut forms,&mut page,"var target=document.getElementById('target');target.style.transform='translateZ(0) translate(10px,20px)';");
    let target=id(&doc,"target");let raw=doc.attr(target,"style").unwrap().to_owned();
    for value in ["translateZ(1e-999px)","translate3d(1px,2px,-1e-46px)"] {
        let commits=page.dom_commit_generation();
        let source=format!("target.style.transform='{value}';");
        let denied=page.console_eval(&mut doc,&mut forms,&source);
        assert_eq!(denied.errors,1,"nonzero Z must retain the host capability refusal");
        assert_eq!(doc.attr(target,"style"),Some(raw.as_str()));assert_eq!(page.dom_commit_generation(),commits);
        run(&mut doc,&mut forms,&mut page,"if(target.style.transform!=='translateZ(0px) translate(10px, 20px)'||getComputedStyle(target).transform!=='matrix(1, 0, 0, 1, 10, 20)')throw 'zero-Z refusal recovery';");
    }
    run(&mut doc,&mut forms,&mut page,"target.style.setProperty('transform','translateZ(-0em)','important');if(target.style.transform!=='translateZ(0px)'||getComputedStyle(target).transform!=='matrix(1, 0, 0, 1, 0, 0)')throw 'zero-Z identity readback';if(target.style.removeProperty('transform')!=='translateZ(0px)')throw 'zero-Z removal';");
    kept(&doc,&forms,&mut page);
}


#[test]
fn absolute_unit_translate_genuine_cssom_computed_geometry_and_native_ownership() {
    let(mut doc,mut forms,mut page)=fixture();
    run(&mut doc,&mut forms,&mut page,r#"
var target=document.getElementById('target'),s=target.style,attr=target.getAttributeNode('style');
s.transform='translate(calc(0.3175cm + 5vw + 5%),calc(12.7Q + 5vh - 4px))';s.translate='0.125in 3.175mm';
if(s.transform!=='translate(calc(5% + 12px + 5vw), calc(8px + 5vh))')throw 'specified absolute-unit function';
if(getComputedStyle(target).transform!=='matrix(1, 0, 0, 1, 57, 38)')throw 'viewport computed list';
if(getComputedStyle(target).translate!=='12px 12px')throw 'viewport computed individual';
var r=target.getBoundingClientRect();if(r.x!==109||r.y!==80)throw 'viewport actual geometry';
s.setProperty('translate','-0.125in 3.175mm','important');
if(getComputedStyle(target).translate!=='-12px 12px'||s.getPropertyPriority('translate')!=='important')throw 'signed viewport lengths';
if(target.getAttributeNode('style')!==attr||attr.ownerElement!==target)throw 'viewport native attribute ownership';
"#);
    kept(&doc,&forms,&mut page);
}


#[test]
fn absolute_unit_translate_native_atomicity_and_recovery() {
    let(mut doc,mut forms,mut page)=fixture();
    run(&mut doc,&mut forms,&mut page,r#"
var target=document.getElementById('target'),s=target.style,attr=target.getAttributeNode('style');
s.transform='translate3d(.125in,-3.175mm,-0Q)';s.translate='calc(.3175cm + 5%) 12.7Q';
if(s.transform!=='translate3d(12px, -12px, 0px)'||getComputedStyle(target).transform!=='matrix(1, 0, 0, 1, 12, -12)')throw 'physical transform readback';
if(getComputedStyle(target).translate!=='calc(5% + 12px) 12px')throw 'physical individual readback';
var r=target.getBoundingClientRect();if(r.x!==69||r.y!==30)throw 'physical native geometry';
if(target.getAttributeNode('style')!==attr||attr.ownerElement!==target)throw 'physical native ownership';
"#);
    let target=id(&doc,"target");let raw=doc.attr(target,"style").unwrap().to_owned();
    for value in ["translateZ(1e-999Q)","translate3d(1in,2mm,-1e-999cm)","translate(calc(10001mm))"] {
        let commits=page.dom_commit_generation();
        let denied=page.console_eval(&mut doc,&mut forms,&format!("target.style.transform='{value}';"));
        assert_eq!(denied.errors,1,"physical capability refusal must remain atomic");
        assert_eq!(doc.attr(target,"style"),Some(raw.as_str()));assert_eq!(page.dom_commit_generation(),commits);
        run(&mut doc,&mut forms,&mut page,"if(target.style.transform!=='translate3d(12px, -12px, 0px)')throw 'physical refusal recovery';");
    }
    run(&mut doc,&mut forms,&mut page,"s.setProperty('transform','translateZ(-0in)','important');if(s.transform!=='translateZ(0px)'||s.getPropertyPriority('transform')!=='important')throw 'physical zero identity';if(s.removeProperty('transform')!=='translateZ(0px)')throw 'physical removal';");
    kept(&doc,&forms,&mut page);
}
