//! Original created BUTTON source-order, native state and atomicity controls.
use super::*;

fn fixture() -> (Document, Forms, Page) {
    let mut doc = crate::html::parse("<html><body><form id=f action='/result'><input id=neighbor name=neighbor value=seed><div id=host></div><button id=parsed type=button name=parsed value=before>Parsed caption</button></form><form id=g action='/other'><div id=destination></div></form><svg id=foreign></svg><template id=inert></template></body></html>");
    doc.scripting_enabled = true;
    let mut forms = Forms::new(&doc);
    let mut page = Page::for_test();
    page.set_location(&current());
    page.set_resource_base(&current());
    assert_eq!(page.start(&mut doc, &mut forms, &[]).errors, 0);
    (doc, forms, page)
}
fn current() -> crate::navigation::Location {
    crate::navigation::address("https://created-button.test/source", &crate::navigation::Location::home()).unwrap()
}
fn id(doc: &Document, name: &str) -> usize {
    (0..doc.nodes.len()).find(|&node| doc.attr(node,"id") == Some(name)).unwrap()
}
fn run(doc: &mut Document, forms: &mut Forms, page: &mut Page, source: &str) {
    let result = page.console_eval(doc,forms,source);
    assert_eq!(result.errors,0,"{source}\n{}",page.report());
    assert!(!page.has_navigation_request());
    assert!(page.take_dynamic_scripts().is_empty());
    assert!(page.take_dynamic_stylesheets().is_empty());
    assert!(page.take_image_changes().2.is_empty());
}
fn controls(forms: &Forms) -> Vec<(usize, Kind, String, String, String, Option<usize>, bool, (usize,usize,usize), bool)> {
    forms.controls.iter().map(|(&node,c)| (node,c.kind,c.name.clone(),c.value.text(),c.caption.clone(),c.owner,c.disabled,
        (c.value.cursor,c.value.anchor,c.value.offset),c.dirty_value)).collect()
}
fn query(doc: &Document, forms: &Forms, owner: &str, submitter: Option<usize>) -> Option<String> {
    forms.submit_request(doc,id(doc,owner),submitter,&current(),&current()).unwrap().location.url.unwrap().query
}

#[test]
fn created_button_accepts_passive_label_caption_but_refuses_associations() {
    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc,&mut forms,&mut page,"var button=document.createElement('button'),label=document.createElement('label');button.id='badge';button.type='button';label.className='ytp-suggested-action-badge-title';label.appendChild(document.createTextNode('Watch now'));button.appendChild(label);document.getElementById('host').appendChild(button);if(!button.isConnected||label.parentNode!==button||button.textContent!=='Watch now')throw 'passive label caption';");
    let node=id(&doc,"badge");
    assert_eq!(forms.controls[&node].caption,"Watch now");
    let (mut doc, mut forms, mut page)=fixture();
    run(&mut doc,&mut forms,&mut page,"var button=document.createElement('button'),label=document.createElement('label');label.setAttribute('for','neighbor');label.textContent='Bad association';");
    let out=page.console_eval(&mut doc,&mut forms,"button.appendChild(label);");
    assert_eq!(out.errors,1,"{}",page.report());
    run(&mut doc,&mut forms,&mut page,"if(label.parentNode!==null||button.childNodes.length!==0)throw 'association changed tree';");
    let (mut doc, mut forms, mut page)=fixture();
    run(&mut doc,&mut forms,&mut page,"var button=document.createElement('button'),label=document.createElement('label'),input=document.createElement('input');label.appendChild(input);");
    let out=page.console_eval(&mut doc,&mut forms,"button.appendChild(label);");
    assert_eq!(out.errors,1,"{}",page.report());
    run(&mut doc,&mut forms,&mut page,"if(label.parentNode!==null||button.childNodes.length!==0)throw 'interactive child changed tree';");
}

#[test]
fn created_button_stages_nested_dismiss_button_as_distinct_control() {
    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc,&mut forms,&mut page,"var outer=document.createElement('button'),dismiss=document.createElement('button');outer.id='outer-badge';dismiss.id='dismiss-badge';dismiss.className='ytp-suggested-action-badge-dismiss-button-icon ytp-button';outer.appendChild(dismiss);document.getElementById('host').appendChild(outer);if(!outer.isConnected||!dismiss.isConnected||dismiss.parentNode!==outer)throw 'nested button tree';var moved=document.createElement('button');moved.id='moved-badge';document.getElementById('host').appendChild(moved);outer.appendChild(moved);if(moved.parentNode!==outer||!moved.isConnected)throw 'connected nested button move';");
    let outer=id(&doc,"outer-badge");
    let dismiss=id(&doc,"dismiss-badge");
    assert!(forms.controls.contains_key(&outer));
    assert!(forms.controls.contains_key(&dismiss));
    assert!(forms.controls.contains_key(&id(&doc,"moved-badge")));
    assert_ne!(outer,dismiss);
    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc,&mut forms,&mut page,"var outer=document.createElement('button'),named=document.createElement('button');named.name='payload';");
    let out=page.console_eval(&mut doc,&mut forms,"outer.appendChild(named);");
    assert_eq!(out.errors,1,"{}",page.report());
    run(&mut doc,&mut forms,&mut page,"if(named.parentNode!==null||outer.childNodes.length!==0)throw 'named nested button changed tree';");
}

#[test]
fn created_button_vue_name_type_caption_then_insertion_has_one_native_model() {
    let (mut doc,mut forms,mut page) = fixture();
    let count = forms.controls.len();
    run(&mut doc,&mut forms,&mut page,r#"
var button=document.createElement('button');button.id='created';
button.setAttribute('name','increment');button.setAttribute('type','button');button.value='payload';
if(button.name!=='increment'||button.type!=='button'||button.value!=='payload'||button.form!==null)throw 'pending reflection';
button.appendChild(document.createTextNode('Increment original counter'));
var emphasis=document.createElement('span');emphasis.appendChild(document.createTextNode(' now'));button.appendChild(emphasis);
if(button.textContent!=='Increment original counter now'||button.parentNode!==null)throw 'ordinary pending caption';
"#);
    let node = id(&doc,"created");
    assert_eq!(forms.controls.len(),count,"Caption construction must not force early native admission");
    assert!(!forms.controls.contains_key(&node));
    run(&mut doc,&mut forms,&mut page,"document.getElementById('host').appendChild(button);if(button.form!==document.getElementById('f')||button.ownerDocument!==document||!button.isConnected)throw 'native owner';");
    let control = &forms.controls[&node];
    assert_eq!(control.kind,Kind::Button);
    assert_eq!(control.name,"increment");
    assert_eq!(control.value.text(),"payload");
    assert_eq!(control.caption,"Increment original counter now");
    assert_eq!(control.owner,Some(id(&doc,"f")));
    assert_eq!(query(&doc,&forms,"f",None).as_deref(),Some("neighbor=seed"));
    run(&mut doc,&mut forms,&mut page,"button.type='submit';");
    assert_eq!(forms.controls[&node].kind,Kind::Submit);
    assert_eq!(query(&doc,&forms,"f",Some(node)).as_deref(),Some("neighbor=seed&increment=payload"));
}

#[test]
fn created_button_reflection_attr_aliases_and_value_default_mode_agree() {
    let (mut doc,mut forms,mut page) = fixture();
    run(&mut doc,&mut forms,&mut page,r#"
var button=document.createElement('button');button.id='created';button.type='button';button.name='first';
var caption=document.createElement('span');caption.appendChild(document.createTextNode('Caption stays'));button.appendChild(caption);document.getElementById('host').appendChild(button);
var effects=0;
button.name={toString:function(){effects++;return 'renamed';}};
button.type={toString:function(){effects++;return 'ReSeT';}};
button.value={toString:function(){effects++;return 'a\r\nb';}};
if(effects!==3||button.name!=='renamed'||button.type!=='reset'||button.value!=='a\r\nb'||button.textContent!=='Caption stays')throw 'ordered native reflection';
var name=button.getAttributeNode('name'),value=button.getAttributeNode('value');
name.value='alias';value.value='latest';
if(button.name!=='alias'||button.value!=='latest'||button.getAttributeNode('name')!==name||document.getElementById('f').alias!==button)throw 'attached Attr aliases';
button.removeAttributeNode(name);if(button.name!==''||name.ownerElement!==null||name.value!=='alias')throw 'name removal';
button.setAttributeNode(name);button.value=null;
if(button.name!=='alias'||button.value!=='null'||button.getAttribute('value')!=='null')throw 'ordinary BUTTON DOMString';
button.type='invalid';if(button.type!=='submit')throw 'invalid type default';
button.removeAttribute('type');if(button.type!=='submit')throw 'missing type default';
button.type='button';button.value='a\r\nb';
"#);
    let node = id(&doc,"created");
    assert_eq!(forms.controls[&node].kind,Kind::Button);
    assert_eq!(forms.controls[&node].name,"alias");
    assert_eq!(forms.controls[&node].caption,"Caption stays");
    assert_eq!(forms.controls[&node].value.text(),"a\r\nb");
    forms.reset(id(&doc,"f"));
    assert_eq!(forms.controls[&node].value.text(),"a\r\nb","Native Reset leaves BUTTON's current value attribute mode intact");
    run(&mut doc,&mut forms,&mut page,"if(button.value!=='a\\r\\nb'||button.textContent!=='Caption stays')throw 'reset current button value';button.removeAttribute('value');if(button.value!=='')throw 'removed value';");
    assert_eq!(forms.controls[&node].value.text(),"");
    run(&mut doc,&mut forms,&mut page,"caption.textContent='Span caption';if(button.textContent!=='Span caption'||button.value!==''||button.form!==document.getElementById('f'))throw 'span caption synchronization';");
    assert_eq!(forms.controls[&node].caption,"Span caption");
    run(&mut doc,&mut forms,&mut page,"button.textContent='Whole caption';if(button.textContent!=='Whole caption'||button.value!==''||button.form!==document.getElementById('f'))throw 'whole caption synchronization';");
    assert_eq!(forms.controls[&node].caption,"Whole caption");
    assert_eq!(forms.controls[&node].value.text(),"");
    assert_eq!(forms.controls[&node].owner,Some(id(&doc,"f")));
}

#[test]
fn created_button_parsed_entity_value_keeps_raw_native_state_and_submission() {
    let mut doc=crate::html::parse("<html><body><form id=f action='/result'><button id=parsed type=button name=before value='a&#13;b&#10;c'>Parsed caption</button></form></body></html>");
    doc.scripting_enabled=true;
    let mut forms=Forms::new(&doc);let mut page=Page::for_test();
    page.set_location(&current());page.set_resource_base(&current());
    assert_eq!(page.start(&mut doc,&mut forms,&[]).errors,0);
    let node=id(&doc,"parsed");
    assert_eq!(doc.attr(node,"value"),Some("a\rb\nc"));
    assert_eq!(forms.controls[&node].value.text(),"a\rb\nc");
    run(&mut doc,&mut forms,&mut page,r#"
var parsed=document.getElementById('parsed');
if(parsed.value!=='a\rb\nc')throw 'raw parsed reflection';
parsed.name='line';parsed.type='submit';
if(parsed.value!=='a\rb\nc'||parsed.textContent!=='Parsed caption'||parsed.form!==document.getElementById('f'))throw 'metadata replaced parsed value';
"#);
    assert_eq!(forms.controls[&node].kind,Kind::Submit);
    assert_eq!(forms.controls[&node].name,"line");
    assert_eq!(forms.controls[&node].value.text(),"a\rb\nc");
    assert_eq!(query(&doc,&forms,"f",Some(node)).as_deref(),Some("line=a%0D%0Ab%0D%0Ac"));
    forms.reset(id(&doc,"f"));
    assert_eq!(forms.controls[&node].value.text(),"a\rb\nc");
    run(&mut doc,&mut forms,&mut page,r#"if(parsed.value!=='a\rb\nc'||parsed.textContent!=='Parsed caption')throw 'parsed Reset changed value mode';"#);
}

#[test]
fn created_button_fragment_moves_preserve_caption_value_owner_and_neighbor_editor() {
    let (mut doc,mut forms,mut page) = fixture();
    let neighbor = id(&doc,"neighbor");
    forms.script_set_value(neighbor,"edited neighbor").unwrap();
    let editor = &mut forms.controls.get_mut(&neighbor).unwrap().value;
    editor.cursor=2;editor.anchor=5;editor.offset=1;
    let preserved = controls(&forms).into_iter().find(|row|row.0==neighbor).unwrap();
    run(&mut doc,&mut forms,&mut page,r#"
var button=document.createElement('button');button.id='created';button.name='move';button.type='submit';button.value='retained';
button.appendChild(document.createTextNode('Move caption'));
var donor=new DocumentFragment(),saved=button;donor.appendChild(button);
if(button.form!==null||button.getRootNode()!==donor)throw 'detached native button';
document.getElementById('host').appendChild(donor);
if(button.form!==document.getElementById('f')||donor.childNodes.length!==0)throw 'first owner';
document.getElementById('destination').appendChild(button);
if(button!==saved||button.form!==document.getElementById('g')||button.value!=='retained')throw 'second owner';
button.parentNode.removeChild(button);donor.appendChild(button);
if(button.form!==null||button.getRootNode()!==donor||button.textContent!=='Move caption')throw 'retained detached state';
document.getElementById('host').appendChild(donor);
"#);
    let node=id(&doc,"created");
    assert_eq!(forms.controls[&node].kind,Kind::Submit);
    assert_eq!(forms.controls[&node].owner,Some(id(&doc,"f")));
    assert_eq!(forms.controls[&node].caption,"Move caption");
    assert_eq!(forms.controls[&node].value.text(),"retained");
    assert_eq!(controls(&forms).into_iter().find(|row|row.0==neighbor),Some(preserved));
    assert_eq!(query(&doc,&forms,"f",Some(node)).as_deref(),Some("neighbor=edited+neighbor&move=retained"));
}

#[test]
fn created_button_context_and_native_interior_refusals_preserve_both_models() {
    let (mut doc,mut forms,mut page) = fixture();
    run(&mut doc,&mut forms,&mut page,"var button=document.createElement('button');button.id='created';button.name='q';button.type='button';button.appendChild(document.createTextNode('Stable caption'));document.getElementById('host').appendChild(button);");
    let node=id(&doc,"created");let host=id(&doc,"host");let foreign=id(&doc,"foreign");let inert=id(&doc,"inert");
    for source in ["document.getElementById('foreign').appendChild(button);","document.getElementById('inert').appendChild(button);","button.innerHTML='<span>replacement</span>';","button.appendChild(document.createElement('input'));"] {
        let original=controls(&forms);let children=[node,host,foreign,inert].map(|node|doc.nodes[node].children.clone());let retained=page.state.retained;
        let outcome=page.console_eval(&mut doc,&mut forms,source);assert_eq!(outcome.errors,1,"{source}\n{}",page.report());
        assert_eq!(controls(&forms),original);assert_eq!([node,host,foreign,inert].map(|node|doc.nodes[node].children.clone()),children);
        // A failed append may have created its argument node first.
        assert!(page.state.retained>=retained);
        assert_eq!(forms.controls[&node].caption,"Stable caption");
    }
    run(&mut doc,&mut forms,&mut page,"button.firstChild.data='replacement';if(button.textContent!=='replacement'||button.value!==''||button.form!==document.getElementById('f'))throw 'caption text write';");
    assert_eq!(forms.controls[&node].caption,"replacement");
    run(&mut doc,&mut forms,&mut page,"var explicit=document.createElement('button');explicit.id='explicit';explicit.name='pending';explicit.type='button';explicit.appendChild(document.createTextNode('Pending'));");
    let explicit=id(&doc,"explicit");
    if let NodeKind::Element{attrs,..}=&mut doc.nodes[explicit].kind {attrs.push(crate::html::Attribute::unqualified("form".into(),"f".into()));}
    page.state.retained += "form".len()+"f".len();
    let before=controls(&forms);let children=doc.nodes[host].children.clone();
    let outcome=page.console_eval(&mut doc,&mut forms,"document.getElementById('host').appendChild(explicit);");
    assert_eq!(outcome.errors,1,"{}",page.report());assert_eq!(controls(&forms),before);assert_eq!(doc.nodes[host].children,children);assert!(!forms.controls.contains_key(&explicit));
    run(&mut doc,&mut forms,&mut page,"var resource=document.createElement('button');resource.id='resource';var image=document.createElement('img');image.id='resource-image';image.src='/unrequested.png';");
    let resource=id(&doc,"resource");let image=id(&doc,"resource-image");
    // Internal caption topology tests admission's independent resource guard.
    doc.nodes[resource].children.push(image);
    let before=controls(&forms);let children=doc.nodes[host].children.clone();
    let outcome=page.console_eval(&mut doc,&mut forms,"document.getElementById('host').appendChild(resource);");
    assert_eq!(outcome.errors,1,"{}",page.report());assert_eq!(controls(&forms),before);assert_eq!(doc.nodes[host].children,children);assert!(!forms.controls.contains_key(&resource));
    assert!(page.take_image_changes().2.is_empty());
}

#[test]
fn created_button_attribute_and_admission_quotas_fail_before_native_publication() {
    let (mut doc,mut forms,mut page)=fixture();
    run(&mut doc,&mut forms,&mut page,"var button=document.createElement('button');button.id='created';button.appendChild(document.createTextNode('Caption'));");
    page.state.rebuild(&doc).unwrap();
    let node=id(&doc,"created");let host=id(&doc,"host");let before=controls(&forms);let retained=page.state.retained;
    let mut bridge=Bridge{doc:&mut doc,forms:&mut forms,state:&mut page.state};
    for (key,text) in [("name","n".repeat(8193)),("value","🦀".repeat(2049))] {
        assert!(bridge.public_attribute(node,crate::html::AttributeName::unqualified(key.into()),Some(text)).is_err());
        assert_eq!(bridge.doc.attr(node,key),None);assert_eq!(controls(bridge.forms),before);assert_eq!(bridge.state.retained,retained);
    }
    bridge.state.retained_limit=retained;
    assert!(bridge.public_attribute(node,crate::html::AttributeName::unqualified("name".into()),Some("growth".into())).is_err());
    assert_eq!(bridge.doc.attr(node,"name"),None);assert_eq!(controls(bridge.forms),before);
    drop(bridge);
    let outcome=page.console_eval(&mut doc,&mut forms,"document.getElementById('host').appendChild(button);");
    assert_eq!(outcome.errors,1,"Native caption storage must be charged before insertion: {}",page.report());
    assert!(doc.nodes[host].children.is_empty());assert!(!forms.controls.contains_key(&node));assert_eq!(controls(&forms),before);assert_eq!(page.state.retained,retained);

    let (mut doc,mut forms,mut page)=fixture();
    run(&mut doc,&mut forms,&mut page,r#"
var button=document.createElement('button');button.id='boundary';button.type='button';
var boundaryName='n',boundaryValue='🦀';
for(var i=0;i<13;i++)boundaryName=boundaryName+boundaryName;
for(var j=0;j<11;j++)boundaryValue=boundaryValue+boundaryValue;
button.name=boundaryName;button.value=boundaryValue;button.appendChild(document.createTextNode('Boundary'));
document.getElementById('host').appendChild(button);
"#);
    let control=&forms.controls[&id(&doc,"boundary")];
    assert_eq!(control.name,"n".repeat(8192));
    assert_eq!(control.value.text(),"🦀".repeat(2048));
    assert_eq!(control.value.text().encode_utf16().count(),forms::MAX_VALUE_UNITS);
}

#[test]
fn created_button_control_and_reset_payload_limits_refuse_without_partial_admission() {
    for existing in ["<input type=hidden>".repeat(forms::MAX_CONTROLS),(0..32).map(|_|format!("<input value='{}'>","x".repeat(forms::MAX_VALUE_UNITS))).collect::<String>()] {
        let mut doc=crate::html::parse(&format!("<html><body><form id=f><div id=host></div>{existing}</form></body></html>"));doc.scripting_enabled=true;
        let mut forms=Forms::new(&doc);let text:Vec<_>=forms.controls.iter().filter(|(_,c)|c.kind==Kind::Text).map(|(&n,_)|n).collect();
        for node in text {forms.script_set_value(node,"").unwrap();}
        let mut page=Page::for_test();assert_eq!(page.start(&mut doc,&mut forms,&[]).errors,0);
        run(&mut doc,&mut forms,&mut page,"var button=document.createElement('button');button.id='created';button.appendChild(document.createTextNode('Caption'));");
        let node=id(&doc,"created");let host=id(&doc,"host");
        // The pending attribute is a fixture so the admission boundary is
        // exercised independently of an earlier attribute payload check.
        if let NodeKind::Element{attrs,..}=&mut doc.nodes[node].kind {attrs.push(crate::html::Attribute::unqualified("name".into(),"q".into()));}
        page.state.retained += "name".len()+"q".len();
        page.state.rebuild(&doc).unwrap();
        let before=controls(&forms);let retained=page.state.retained;
        let result=page.console_eval(&mut doc,&mut forms,"document.getElementById('host').appendChild(button);");
        assert_eq!(result.errors,1,"{}",page.report());assert_eq!(controls(&forms),before);assert!(!forms.controls.contains_key(&node));assert!(doc.nodes[host].children.is_empty());assert_eq!(page.state.retained,retained);
    }
}

#[test]
fn created_button_parsed_select_parent_refuses_type_changes_atomically_but_reflects_name_value() {
    let mut doc=crate::html::parse("<html><body><form id=f><input id=neighbor name=neighbor value=seed><select id=select><button id=button type=button name=before value=seed>Caption</button></select></form></body></html>");
    doc.scripting_enabled=true;
    let mut forms=Forms::new(&doc);let mut page=Page::for_test();
    page.set_location(&current());
    assert_eq!(page.start(&mut doc,&mut forms,&[]).errors,0);
    run(&mut doc,&mut forms,&mut page,r#"
var button=document.getElementById('button'),select=document.getElementById('select');
if(button.parentNode!==select||button.type!=='button')throw 'actual parsed SELECT parent';
button.name='updated';button.value='raw\r\nvalue';
var nameAlias=button.getAttributeNode('name');nameAlias.value='via-alias';
var typeAlias=button.getAttributeNode('type'),incoming=document.createAttribute('type');incoming.value='invalid';
if(button.name!=='via-alias'||button.value!=='raw\r\nvalue'||button.form!==document.getElementById('f'))throw 'preserved native reflection';
"#);
    let node=id(&doc,"button");let select=id(&doc,"select");
    assert_eq!(doc.nodes.parent(node),Some(select));
    assert_eq!(forms.controls[&node].kind,Kind::Button);
    assert_eq!(forms.controls[&node].name,"via-alias");
    assert_eq!(forms.controls[&node].value.text(),"raw\r\nvalue");
    for source in ["button.type='invalid';","button.type='button';","button.setAttribute('type','invalid');",
        "button.removeAttribute('type');","button.setAttributeNS(null,'type','');","button.removeAttributeNS(null,'type');",
        "typeAlias.value='invalid';","button.removeAttributeNode(typeAlias);","button.setAttributeNode(incoming);","button.setAttributeNodeNS(incoming);"] {
        let model=controls(&forms);let parents=doc.nodes.parents().clone();let connected=doc.nodes.connections();
        let children=doc.nodes.iter().map(|entry|entry.children.clone()).collect::<Vec<_>>();
        let identities=page.state.attributes.iter().map(|attr|(attr.owner,attr.name.qualified.code_units().collect::<Vec<u16>>(),attr.value.scalar().unwrap().to_owned())).collect::<Vec<_>>();
        let retained=page.state.retained;let commits=page.state.dom_commits;
        let result=page.console_eval(&mut doc,&mut forms,source);
        assert_eq!(result.errors,1,"{source}\n{}",page.report());
        assert_eq!(controls(&forms),model,"{source}");assert_eq!(*doc.nodes.parents(),parents);assert_eq!(doc.nodes.connections(),connected);
        assert_eq!(doc.nodes.iter().map(|entry|entry.children.clone()).collect::<Vec<_>>(),children);
        assert_eq!(page.state.attributes.iter().map(|attr|(attr.owner,attr.name.qualified.code_units().collect::<Vec<u16>>(),attr.value.scalar().unwrap().to_owned())).collect::<Vec<_>>(),identities);
        assert_eq!(doc.attr(node,"type"),Some("button"));assert_eq!(page.state.retained,retained);assert_eq!(page.state.dom_commits,commits);
        run(&mut doc,&mut forms,&mut page,"if(button.type!=='button'||button.getAttributeNode('type')!==typeAlias||typeAlias.ownerElement!==button||typeAlias.value!=='button'||incoming.ownerElement!==null||incoming.value!=='invalid')throw 'failed type transaction published state';");
    }
    run(&mut doc,&mut forms,&mut page,"button.name='still-name';button.value='still-value';if(button.name!=='still-name'||button.value!=='still-value'||button.type!=='button')throw 'name/value policy was narrowed';");
    assert_eq!(forms.controls[&node].kind,Kind::Button);
    assert_eq!(forms.controls[&node].name,"still-name");assert_eq!(forms.controls[&node].value.text(),"still-value");
}

#[test]
fn created_button_caption_ancestry_preserves_exact_tree_depth_boundary_and_recovery() {
    let (mut doc,mut forms,mut page)=fixture();
    run(&mut doc,&mut forms,&mut page,r#"
var boundaryRoot=document.createElement('div'),boundaryTail=boundaryRoot;
for(var depth=1;depth<128;depth++){
 var next=document.createElement('div');boundaryTail.appendChild(next);boundaryTail=next;
}
var beyond=document.createElement('span');
if(boundaryTail.getRootNode()!==boundaryRoot||boundaryRoot.isConnected||boundaryTail.parentNode===null)throw 'exact admitted depth';
"#);
    let root=doc.nodes.iter().enumerate().find_map(|(node,entry)|
        (page.state.dom.created.contains(&node) && tag(&doc,node)=="div"
            && doc.nodes.parent(node).is_none() && !entry.children.is_empty()).then_some(node)).unwrap();
    let mut tail=root;let mut depth=1;
    while let Some(&child)=doc.nodes[tail].children.first() {tail=child;depth+=1;}
    assert_eq!(depth,128,"The original maximum tree must remain admissible");
    let beyond=doc.nodes.iter().enumerate().find_map(|(node,_)|
        (page.state.dom.created.contains(&node) && tag(&doc,node)=="span" && doc.nodes.parent(node).is_none()).then_some(node)).unwrap();
    {
        let mut bridge=Bridge{doc:&mut doc,forms:&mut forms,state:&mut page.state};
        assert!(bridge.validate_button_children(tail,&[beyond]).is_ok(),"An exactly exhausted128-step ancestry is complete");
        // Internal cycle control: completing128steps is not sufficient when
        // ancestry is still present. Restore the synthetic link immediately.
        bridge.doc.nodes.set_wrong_parent(root,Some(root));
        assert!(bridge.validate_button_children(tail,&[beyond]).unwrap_err().contains("BUTTON caption ancestry limit"));
        bridge.doc.nodes.set_wrong_parent(root,None);
    }
    let model=controls(&forms);let parents=doc.nodes.parents().clone();let connected=doc.nodes.connections();
    let children=doc.nodes.iter().map(|entry|entry.children.clone()).collect::<Vec<_>>();
    let retained=page.state.retained;let commits=page.state.dom_commits;
    let result=page.console_eval(&mut doc,&mut forms,"boundaryTail.appendChild(beyond);");
    assert_eq!(result.errors,1,"{}",page.report());
    assert!(page.report().contains("DOM tree depth limit reached"),"{}",page.report());
    assert_eq!(controls(&forms),model);assert_eq!(*doc.nodes.parents(),parents);assert_eq!(doc.nodes.connections(),connected);
    assert_eq!(doc.nodes.iter().map(|entry|entry.children.clone()).collect::<Vec<_>>(),children);
    assert_eq!(page.state.retained,retained);assert_eq!(page.state.dom_commits,commits);
    run(&mut doc,&mut forms,&mut page,"if(boundaryTail.getRootNode()!==boundaryRoot||beyond.parentNode!==null||boundaryRoot.isConnected)throw 'partial depth mutation';document.title='Exact depth recovered';");
    assert_eq!(doc.title,"Exact depth recovered");
}

#[test]
fn created_button_deep_import_preserves_component_caption_and_inert_source() {
    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc, &mut forms, &mut page, r#"
var template=document.getElementById('inert');
template.innerHTML='<button type="button" value="action"><icon-box><svg viewBox="0 0 10 10"><path d="M1 1L9 9"/></svg></icon-box><div><span>Show</span> details</div></button>';
var source=template.content.firstChild, copy=document.importNode(template.content,true), item=copy.firstChild;
if(item===source||item.firstChild===source.firstChild||item.textContent!=='Show details')throw 'deep copy';
item.id='imported-control';
document.getElementById('host').appendChild(copy);
if(item.form!==document.getElementById('f')||item.value!=='action'||source.isConnected)throw 'ownership';
"#);
    let node = id(&doc, "imported-control");
    assert_eq!(forms.controls[&node].caption, "Show details");
    assert_eq!(forms.controls[&node].kind, Kind::Button);
    assert_eq!(forms.controls[&node].owner, Some(id(&doc, "f")));
    assert!(page.take_image_changes().2.is_empty());
}

#[test]
fn created_button_passive_replace_child_updates_native_caption_and_preserves_owner() {
    let (mut doc,mut forms,mut page)=fixture();
    run(&mut doc,&mut forms,&mut page,r#"
var button=document.createElement('button');button.id='created';button.name='submitter';
button.type='submit';button.value='selected';
var outer=document.createElement('span'),old=document.createTextNode('Old');
outer.appendChild(old);button.appendChild(outer);
document.getElementById('host').appendChild(button);
var replacement=document.createElement('span');replacement.textContent='New caption';
if(outer.replaceChild(replacement,old)!==old||old.parentNode!==null||old.isConnected||
   replacement.parentNode!==outer||!replacement.isConnected||button.textContent!=='New caption'||
   button.form!==document.getElementById('f')||button.value!=='selected')
    throw 'native caption replacement';
"#);
    let node=id(&doc,"created");
    assert_eq!(forms.controls[&node].caption,"New caption");
    assert_eq!(query(&doc,&forms,"f",Some(node)).as_deref(),Some("neighbor=seed&submitter=selected"));
    run(&mut doc,&mut forms,&mut page,r#"
var label=document.createTextNode('Search');
if(button.replaceChild(label,outer)!==outer||outer.parentNode!==null||!label.isConnected||
   button.textContent!=='Search'||replacement.isConnected)throw 'direct caption replacement';
var resource=document.createElement('img');resource.src='/unrequested.png';
var input=document.createElement('input');
var move=document.createElement('span');move.textContent='Moved';
var donor=document.createDocumentFragment();donor.appendChild(move);
if(button.replaceChild(move,label)!==label||donor.firstChild!==null||move.parentNode!==button||
   button.textContent!=='Moved')throw 'caption from fragment';
var second=document.createElement('span');second.textContent='Same button';
// Build both children before admitting this second native button.
var siblingButton=document.createElement('button'),first=document.createTextNode('First ');
siblingButton.id='sibling';siblingButton.appendChild(first);siblingButton.appendChild(second);
document.getElementById('host').appendChild(siblingButton);
if(siblingButton.replaceChild(second,first)!==first||siblingButton.childNodes.length!==1||
   siblingButton.firstChild!==second||siblingButton.textContent!=='Same button')throw 'same caption owner';
if(siblingButton.replaceChild(second,second)!==second||siblingButton.firstChild!==second||
   siblingButton.childNodes.length!==1)throw 'self caption replacement';
var guarded=document.createElement('span');guarded.textContent='Guarded';
var other=document.createElement('button');other.appendChild(guarded);document.getElementById('destination').appendChild(other);
"#);
    let before=controls(&forms);
    let links=doc.nodes[node].children.clone();
    assert_eq!(forms.controls[&node].caption,"Moved");
    assert_eq!(forms.controls[&id(&doc,"sibling")].caption,"Same button");
    for source in ["button.replaceChild(resource,move);","button.replaceChild(input,move);",
        "button.replaceChild(guarded,move);"] {
        assert_eq!(page.console_eval(&mut doc,&mut forms,source).errors,1,"{source}: {}",page.report());
        assert_eq!(controls(&forms),before);
        assert_eq!(doc.nodes[node].children,links);
        assert!(page.take_image_changes().2.is_empty());
        assert!(page.take_dynamic_scripts().is_empty());
    }
    run(&mut doc,&mut forms,&mut page,r#"
var destination=document.getElementById('destination'), placeholder=document.createElement('span');
destination.appendChild(placeholder);
if(destination.replaceChild(move,placeholder)!==placeholder||move.parentNode!==destination||
   button.textContent!==''||button.form!==document.getElementById('f')||button.value!=='selected')
    throw 'source caption replacement';
"#);
    assert_eq!(forms.controls[&node].caption,"");
    assert_eq!(query(&doc,&forms,"f",Some(node)).as_deref(),Some("neighbor=seed&submitter=selected"));
}

#[test]
fn created_button_replace_child_splices_a_whole_fragment_atomically() {
    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc, &mut forms, &mut page, r#"
var button=document.getElementById('parsed'), old=button.firstChild;
var donor=document.createDocumentFragment(), left=document.createElement('span');
var right=document.createTextNode(' results');
left.textContent='Find';donor.appendChild(left);donor.appendChild(right);
if(button.replaceChild(donor,old)!==old || old.isConnected || old.parentNode!==null ||
   donor.firstChild!==null || button.firstChild!==left || button.lastChild!==right ||
   !left.isConnected || !right.isConnected || button.value!=='before' ||
   button.form!==document.getElementById('f'))throw 'fragment transfer';
"#);
    let node = id(&doc, "parsed");
    assert_eq!(forms.controls[&node].caption, "Find results");
    run(&mut doc, &mut forms, &mut page, r#"
var text=left.firstChild;
donor.appendChild(document.createTextNode('Show'));
if(left.replaceChild(donor,text)!==text || donor.firstChild!==null || text.isConnected)
    throw 'nested caption';
var blocked=document.createDocumentFragment(), safe=document.createTextNode('blocked');
var input=document.createElement('input');
blocked.appendChild(safe);blocked.appendChild(input);
"#);
    assert_eq!(forms.controls[&node].caption, "Show results");
    let before = controls(&forms);
    let result = page.console_eval(&mut doc, &mut forms, "button.replaceChild(blocked,left);");
    assert_eq!(result.errors, 1);
    assert_eq!(controls(&forms), before);
    run(&mut doc, &mut forms, &mut page, r#"
if(blocked.firstChild!==safe || blocked.lastChild!==input || input.parentNode!==blocked ||
   button.firstChild!==left || !left.isConnected || right.parentNode!==button)
    throw 'atomic refusal';
if(button.replaceChild(donor,right)!==right || right.isConnected ||
   button.lastChild!==left || button.textContent!=='Show')throw 'empty fragment';
"#);
    assert_eq!(forms.controls[&node].caption, "Show");
    assert_eq!(forms.controls[&node].owner, Some(id(&doc, "f")));
}

#[test]
fn created_button_alternating_captions_reuse_retained_storage() {
    let (mut doc, mut forms, mut page) = fixture();
    let node = id(&doc, "parsed");
    run(&mut doc, &mut forms, &mut page, r#"
var target=document.getElementById('parsed'), short=target.firstChild;
var longLabel=document.createTextNode('A much longer caption than the original button');
target.replaceChild(longLabel,short);
"#);
    let capacity = forms.controls[&node].caption.capacity();
    for _ in 0..3 {
        run(&mut doc, &mut forms, &mut page, "target.replaceChild(short,longLabel);");
        assert_eq!(forms.controls[&node].caption, "Parsed caption");
        assert_eq!(forms.controls[&node].caption.capacity(), capacity);
        run(&mut doc, &mut forms, &mut page, "target.replaceChild(longLabel,short);");
        assert_eq!(forms.controls[&node].caption, "A much longer caption than the original button");
        assert_eq!(forms.controls[&node].caption.capacity(), capacity);
    }
}

#[test]
fn created_button_passive_child_edits_refresh_caption_and_preserve_submission() {
    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc, &mut forms, &mut page, r#"
var button=document.createElement('button');button.id='created';button.name='choice';
button.type='submit';button.value='send';
var wrapper=document.createElement('span');button.appendChild(wrapper);
document.getElementById('host').appendChild(button);
var label=document.createElement('span');label.textContent='Results';
if(wrapper.appendChild(label)!==label || !label.isConnected)throw 'nested append';
var prefix=document.createTextNode('Show ');
if(wrapper.insertBefore(prefix,label)!==prefix || wrapper.firstChild!==prefix)
    throw 'nested insertion';
var suffix=document.createTextNode(' now');
if(button.appendChild(suffix)!==suffix || button.textContent!=='Show Results now')
    throw 'native append';
"#);
    let node = id(&doc, "created");
    assert_eq!(forms.controls[&node].caption, "Show Results now");
    run(&mut doc, &mut forms, &mut page, r#"
if(wrapper.appendChild(prefix)!==prefix || wrapper.lastChild!==prefix ||
   wrapper.insertBefore(prefix,label)!==prefix || wrapper.firstChild!==prefix)
    throw 'same parent move';
if(button.removeChild(suffix)!==suffix || suffix.isConnected || suffix.parentNode!==null ||
   wrapper.removeChild(prefix)!==prefix || prefix.isConnected ||
   button.form!==document.getElementById('f') || button.value!=='send')throw 'removal';
var resource=document.createElement('img'), other=document.createElement('button');
var inside=document.createTextNode('Other');other.appendChild(inside);
document.getElementById('host').appendChild(other);
"#);
    assert_eq!(forms.controls[&node].caption, "Results");
    let before = controls(&forms);
    for source in ["wrapper.appendChild(resource);",
        "wrapper.appendChild(inside);"] {
        assert_eq!(page.console_eval(&mut doc, &mut forms, source).errors, 1, "{source}");
        assert_eq!(controls(&forms), before);
        assert!(page.take_image_changes().2.is_empty());
    }
    run(&mut doc, &mut forms, &mut page, r#"
if(wrapper.firstChild!==label || wrapper.lastChild!==label || inside.parentNode!==other ||
   resource.parentNode!==null)throw 'guarded tree';
"#);
    assert_eq!(query(&doc, &forms, "f", Some(node)).as_deref(), Some("neighbor=seed&choice=send"));
}

#[test]
fn created_button_remove_slot_preserves_native_state_and_allows_reinsertion() {
    let (mut doc, mut forms, mut page) = fixture();
    run(&mut doc, &mut forms, &mut page, r#"
var host=document.getElementById('host'), button=document.createElement('button');
button.id='with-slot';button.name='action';button.value='go';
var slot=document.createElement('slot'), label=document.createTextNode('Search');
slot.appendChild(label);button.appendChild(slot);host.appendChild(button);
"#);
    let node = id(&doc, "with-slot");
    assert_eq!(forms.controls[&node].caption, "Search");
    run(&mut doc, &mut forms, &mut page, r#"
if(button.removeChild(slot)!==slot || button.firstChild!==null ||
   slot.parentNode!==null || slot.isConnected || label.isConnected ||
   slot.firstChild!==label || button.value!=='go')throw 'slot removal';
"#);
    assert_eq!(forms.controls[&node].caption, "");
    assert_eq!(query(&doc, &forms, "f", Some(node)).as_deref(), Some("neighbor=seed&action=go"));
    run(&mut doc, &mut forms, &mut page, r#"
if(button.insertBefore(slot,null)!==slot || !label.isConnected ||
   slot.parentNode!==button || button.form!==document.getElementById('f'))throw 'slot reinsertion';
"#);
    assert_eq!(forms.controls[&node].caption, "Search");
}
