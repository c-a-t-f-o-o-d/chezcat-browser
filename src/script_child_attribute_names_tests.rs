//! Initial child name snapshots read ordered native attributes without mutation.
use super::*;
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,s:&str){assert_eq!(p.console_eval(d,f,s).errors,0,"{s}\n{}",p.report());}
fn fixture()->(Document,Forms,Page){
    let mut d=crate::html::parse("<!doctype html><html><body><p id=target></p></body></html>");d.scripting_enabled=true;
    let mut f=Forms::new(&d);let mut p=Page::new();p.set_location(&crate::navigation::address("https://child-names.test/",&crate::navigation::Location::home()).unwrap());
    assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);
    run(&mut d,&mut f,&mut p,"var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,child=w.document,body=child.body,mainNames=Element.prototype.getAttributeNames,childNames=w.Element.prototype.getAttributeNames;");
    (d,f,p)
}
fn attributes(p:&mut Page)->&mut Vec<crate::html::Attribute>{let NodeKind::Element{attrs,..}=&mut p.state.blank_frames[0].document.nodes[3].kind else{panic!("child body")};attrs}

#[test]
fn child_attribute_names_canonical_methods_brands_ignored_arguments_and_array_realms(){
    let(mut d,mut f,mut p)=fixture();
    run(&mut d,&mut f,&mut p,r#"
var calls=0,ignored={toString:function(){calls++;throw 'converted';}};
for(var node of [child.documentElement,child.head,body]){
 var a=node.getAttributeNames(ignored),b=mainNames.call(node,ignored);
 if(node.getAttributeNames!==childNames||Object.hasOwn(node,'getAttributeNames')||a.length||b.length||!(a instanceof w.Array)||a instanceof Array||!(b instanceof Array)||b instanceof w.Array)throw 'canonical method and array realm';
}
if(calls||childNames===mainNames||childNames.length!==0||childNames.name!=='getAttributeNames')throw 'metadata and ignored conversion';
for(var node of [child,{},null]){var caught;try{childNames.call(node);}catch(e){caught=e;}if(!(caught instanceof w.TypeError))throw 'child native brand realm';}
w.Element.prototype.getAttributeNames=function(){return 'author';};if(body.getAttributeNames()!=='author'||mainNames.call(body).length)throw 'author shadow and saved native method';w.Element.prototype.getAttributeNames=childNames;
"#);
}

#[test]
fn child_attribute_names_keep_duplicate_qualified_order_raw_units_and_snapshots(){
    let(mut d,mut f,mut p)=fixture();
    for uri in ["urn:first","urn:second"]{attributes(&mut p).push(crate::html::Attribute{name:crate::html::AttributeName{qualified:"same".into(),namespace:vec![crate::html::AttributeNamespace{uri:uri.into(),prefix:None,local:"same".into()}]},value:"unused".into()});}
    for unit in [0xd800,0xfffd]{attributes(&mut p).push(crate::html::Attribute{name:crate::html::AttributeName::unqualified_dom(DomString::from_units(&[0x78,unit],usize::MAX).unwrap()),value:"unused".into()});}
    run(&mut d,&mut f,&mut p,r#"var old=body.getAttributeNames();if(old.join('|')!=='same|same|x\ud800|x\ufffd'||old[2]===old[3]||mainNames.call(body).join('|')!==old.join('|'))throw 'ordered exact native names';"#);
    attributes(&mut p).remove(0);attributes(&mut p).push(crate::html::Attribute::unqualified("last".into(),String::new()));
    run(&mut d,&mut f,&mut p,r#"var next=body.getAttributeNames();if(old.join('|')!=='same|same|x\ud800|x\ufffd'||next.join('|')!=='same|x\ud800|x\ufffd|last'||old===next)throw 'snapshot versus live list';"#);
}

#[test]
fn child_attribute_names_origin_denial_and_native_caller_recovery(){
    let(mut d,mut f,mut p)=fixture();attributes(&mut p).push(crate::html::Attribute::unqualified("native".into(),String::new()));
    run(&mut d,&mut f,&mut p,"var own=w.Function('return document.body.getAttributeNames();'),foreign=w.Function('node','return Element.prototype.getAttributeNames.call(node);'),root=document.body;if(own()[0]!=='native'||foreign(root).length)throw 'same-origin setup';");
    p.set_location(&crate::navigation::address("https://other-child-names.test/",&crate::navigation::Location::home()).unwrap());
    let before=(d.nodes.len(),p.state.retained,p.state.dom_commits);
    for source in ["mainNames.call(body);","childNames.call(body);","foreign(root);"]{
        assert_eq!(p.console_eval(&mut d,&mut f,source).errors,1,"{source}");assert!(p.report().contains("same-origin"),"{}",p.report());
        assert_eq!((d.nodes.len(),p.state.retained,p.state.dom_commits),before);
        run(&mut d,&mut f,&mut p,"if(own()[0]!=='native'||mainNames.call(root).length)throw 'caller recovery';");
    }
}

#[test]
fn child_attribute_names_native_resource_refusals_preserve_storage_and_recover(){
    let(mut d,mut f,mut p)=fixture();attributes(&mut p).push(crate::html::Attribute::unqualified("native".into(),String::new()));
    let Value::Host(body)=p.runtime.execute("body",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap()else{panic!("child body")};
    let before=format!("{:?}",p.state.blank_frames[0].document.nodes);let retained=p.state.retained;let limit=p.state.retained_limit;let commits=p.state.dom_commits;
    for refusal in 0..4{
        p.begin_job();match refusal{0=>p.state.host_work=0,1=>p.state.copy_work=0,2=>p.state.retained_limit=retained,_=>p.state.execution_deadline=Some(Instant::now())};
        assert!(Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}.attribute_names(body).is_err());
        assert_eq!(format!("{:?}",p.state.blank_frames[0].document.nodes),before);assert_eq!((p.state.retained,p.state.dom_commits),(retained,commits));
        p.state.execution_deadline=None;p.state.retained_limit=limit;p.begin_job();
        let names=Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}.attribute_names(body).unwrap();assert_eq!(names.len(),1);assert_eq!(names[0],"native");
    }
}
