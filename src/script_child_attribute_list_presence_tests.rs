//! Native attribute-list presence reads the genuine current Element storage.
use super::*;
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,s:&str){p.begin_job();p.runtime.execute(s,&mut Bridge{doc:d,forms:f,state:&mut p.state}).unwrap();}
fn fixture()->(Document,Forms,Page){let mut d=crate::html::parse_loaded_document("<!doctype html><html><body><p id=target></p><svg id=svg></svg></body></html>",&||Ok(())).unwrap();d.scripting_enabled=true;let mut f=Forms::new(&d);let mut p=Page::new();let location=crate::navigation::address("https://dataset-inspection.test/source",&crate::navigation::Location::home()).unwrap();p.set_location(&location);p.set_resource_base(&location);assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)}

fn child_fixture()->(Document,Forms,Page){
    let(mut d,mut f,mut p)=fixture();
    run(&mut d,&mut f,&mut p,"var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,childDoc=w.document,childBody=childDoc.body,mainPresence=Element.prototype.hasAttributes,childPresence=w.Element.prototype.hasAttributes;");
    (d,f,p)
}

#[test]
fn attribute_list_presence_child_elements_use_canonical_methods_and_actual_lists(){
    let(mut d,mut f,mut p)=child_fixture();
    run(&mut d,&mut f,&mut p,r#"
var calls=0,ignored={toString:function(){calls++;throw 'ignored conversion';}};
for(var node of [childDoc.documentElement,childDoc.head,childBody]){
 if(node.hasAttributes!==childPresence||Object.hasOwn(node,'hasAttributes')||node.hasAttributes(ignored)!==false||mainPresence.call(node,ignored)!==false)throw 'child canonical empty list';
}
if(calls||childPresence===mainPresence||childPresence.length!==0)throw 'method metadata and ignored arguments';
var caught;try{childPresence.call(childDoc);}catch(e){caught=e;}if(!(caught instanceof w.TypeError))throw 'child Document is not Element';
w.Element.prototype.hasAttributes=function(){return 'author';};if(childBody.hasAttributes()!=='author'||mainPresence.call(childBody)!==false)throw 'author method shadow';w.Element.prototype.hasAttributes=childPresence;
"#);
    let outcome=p.console_eval(&mut d,&mut f,"childBody.hasAttributes=function(){return true;};");
    assert_eq!(outcome.errors,1,"{}",p.report());
    assert!(p.report().contains("Blank child native writes and navigation are not implemented"),"{}",p.report());
    run(&mut d,&mut f,&mut p,"if(childBody.hasAttributes!==childPresence||childBody.hasAttributes()!==false)throw 'refused own write changed method';");
    // Set up actual native storage without admitting a new child mutation API.
    let body=3;
    let NodeKind::Element{attrs,..}=&mut p.state.blank_frames[0].document.nodes[body].kind else{panic!("child Element")};
    attrs.push(crate::html::Attribute::unqualified("data-empty".into(),String::new()));
    run(&mut d,&mut f,&mut p,"if(childBody.hasAttributes()!==true||mainPresence.call(childBody)!==true||childDoc.head.hasAttributes()!==false)throw 'actual nonempty child list';");
    let NodeKind::Element{attrs,..}=&mut p.state.blank_frames[0].document.nodes[body].kind else{unreachable!()};attrs.clear();
    run(&mut d,&mut f,&mut p,"if(childPresence.call(childBody)!==false)throw 'current empty child list';");
}

#[test]
fn attribute_list_presence_child_caller_origin_denial_and_recovery(){
    let(mut d,mut f,mut p)=child_fixture();
    run(&mut d,&mut f,&mut p,"var ownPresence=w.Function('return document.body.hasAttributes();'),foreignPresence=w.Function('node','return Element.prototype.hasAttributes.call(node);'),rootBody=document.body;if(ownPresence()!==false||foreignPresence(rootBody)!==false)throw 'same-origin setup';");
    p.set_location(&crate::navigation::address("https://other-presence.test/",&crate::navigation::Location::home()).unwrap());
    let before=(d.nodes.len(),p.state.retained,p.state.dom_commits,p.state.attributes.len());
    for source in ["mainPresence.call(childBody);","childPresence.call(childBody);","foreignPresence(rootBody);"]{
        let outcome=p.console_eval(&mut d,&mut f,source);assert_eq!(outcome.errors,1,"{source}: {}",p.report());assert!(p.report().contains("same-origin"),"{source}: {}",p.report());
        assert_eq!((d.nodes.len(),p.state.retained,p.state.dom_commits,p.state.attributes.len()),before);
        run(&mut d,&mut f,&mut p,"if(ownPresence()!==false||mainPresence.call(rootBody)!==false)throw 'native caller recovery';");
    }
}

#[test]
fn attribute_list_presence_child_native_budget_refusal_is_read_only_and_recovers(){
    let(mut d,mut f,mut p)=child_fixture();
    let Value::Host(body)=p.runtime.execute("childBody",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap()else{panic!("child body handle")};
    let before=format!("{:?}",p.state.blank_frames[0].document.nodes);let retained=p.state.retained;let commits=p.state.dom_commits;
    for expired in [false,true]{
        p.begin_job();if expired{p.state.execution_deadline=Some(Instant::now());}else{p.state.host_work=0;}
        assert!(Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}.call(body,"hasAttributes",&[]).is_err());
        p.state.execution_deadline=None;p.begin_job();p.state.copy_work=0;p.state.retained=p.state.retained_limit;
        assert!(matches!(Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}.call(body,"hasAttributes",&[]).unwrap(),Value::Bool(false)));
        assert_eq!(format!("{:?}",p.state.blank_frames[0].document.nodes),before);assert_eq!(p.state.dom_commits,commits);p.state.retained=retained;
    }
}
