//! Expanded-name reads retain the genuine initial child Element and caller.
use super::*;
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,s:&str){assert_eq!(p.console_eval(d,f,s).errors,0,"{s}\n{}",p.report());}
fn fixture()->(Document,Forms,Page){
    let mut d=crate::html::parse("<!doctype html><html><body><p id=target></p></body></html>");d.scripting_enabled=true;
    let mut f=Forms::new(&d);let mut p=Page::new();p.set_location(&crate::navigation::address("https://child-namespace.test/",&crate::navigation::Location::home()).unwrap());
    assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);
    run(&mut d,&mut f,&mut p,"var frame=document.createElement('iframe');frame.hidden=true;document.body.appendChild(frame);var w=frame.contentWindow,child=w.document,body=child.body,has=Element.prototype.hasAttributeNS,get=Element.prototype.getAttributeNS,childHas=w.Element.prototype.hasAttributeNS,childGet=w.Element.prototype.getAttributeNS;");
    (d,f,p)
}
fn attributes(p:&mut Page)->&mut Vec<crate::html::Attribute>{let NodeKind::Element{attrs,..}=&mut p.state.blank_frames[0].document.nodes[3].kind else{panic!("child body")};attrs}
fn add(p:&mut Page,uri:Option<DomString>,local:DomString,qualified:DomString,value:DomString){
    attributes(p).push(crate::html::Attribute{name:crate::html::AttributeName{qualified,namespace:uri.map(|uri|vec![crate::html::AttributeNamespace{uri,prefix:Some("p".into()),local}]).unwrap_or_default()},value});
}

#[test]
fn child_namespace_reads_canonical_metadata_brands_binding_order_and_abrupt_identity(){
    let(mut d,mut f,mut p)=fixture();
    run(&mut d,&mut f,&mut p,r#"
for(var entry of [['hasAttributeNS',childHas,false],['getAttributeNS',childGet,null]]){
 var name=entry[0],method=entry[1],desc=Object.getOwnPropertyDescriptor(w.Element.prototype,name);
 if(body[name]!==method||Object.hasOwn(body,name)||method.name!==name||method.length!==2||desc.value!==method||!desc.writable||!desc.enumerable||!desc.configurable)throw 'canonical metadata';
 var calls=0,poison={toString:function(){calls++;throw 'converted';}};
 for(var receiver of [child,{},null,Object.create(w.Element.prototype)]){var error;try{method.call(receiver,poison,poison);}catch(e){error=e;}if(!(error instanceof w.TypeError)||calls)throw 'brand before conversion';}
 var error;try{method.call(body,poison);}catch(e){error=e;}if(!(error instanceof w.TypeError)||calls)throw 'arity before conversion';
 var order='',ns={toString:function(){order+='n';return 'urn:x';}},local={toString:function(){order+='l';return 'missing';}};
 if(method.call(body,ns,local)!==entry[2]||order!=='nl')throw 'ordered once conversion';
 var thrown={},seen=false;try{method.call(body,{toString:function(){throw thrown;}},local);}catch(e){seen=e===thrown;}if(!seen||order!=='nl')throw 'abrupt namespace identity';
 var error;try{method.call(body,Symbol(), 'missing');}catch(e){error=e;}if(!(error instanceof w.TypeError))throw 'symbol namespace';
 w.Element.prototype[name]=function(){return 'author';};if(body[name]()!=='author'||method.call(body,null,'missing')!==entry[2])throw 'saved native operation';w.Element.prototype[name]=method;
}
"#);
}

#[test]
fn child_namespace_reads_exact_expanded_identity_empty_missing_raw_values_and_live_order(){
    let(mut d,mut f,mut p)=fixture();
    add(&mut p,None,"plain".into(),"plain".into(),String::new().into());
    add(&mut p,Some("urn:x".into()),"Case".into(),"p:Case".into(),"first".into());
    add(&mut p,Some("urn:x".into()),"Case".into(),"q:Case".into(),"second".into());
    add(&mut p,Some(DomString::from_units(&[0x75,0xd800],usize::MAX).unwrap()),DomString::from_units(&[0x78,0xdfff],usize::MAX).unwrap(),"p:raw".into(),DomString::from_units(&[0xd800,0x76,0xdfff],usize::MAX).unwrap());
    run(&mut d,&mut f,&mut p,r#"
for(var m of [has,childHas]){if(!m.call(body,null,'plain')||!m.call(body,'','plain')||!m.call(body,undefined,'plain')||!m.call(body,'urn:x','Case')||m.call(body,'urn:x','case')||m.call(body,'urn:x','p:Case')||m.call(body,'urn:other','Case'))throw 'exact namespace local presence';}
for(var m of [get,childGet]){if(m.call(body,null,'plain')!==''||m.call(body,'','plain')!==''||m.call(body,undefined,'plain')!==''||m.call(body,null,'missing')!==null||m.call(body,'urn:x','Case')!=='first'||m.call(body,'urn:x','case')!==null)throw 'value and missing distinction';}
if(!body.hasAttributeNS('u\ud800','x\udfff')||body.hasAttributeNS('u\ufffd','x\udfff')||body.hasAttributeNS('u\ud800','x\ufffd')||body.getAttributeNS('u\ud800','x\udfff')!=='\ud800v\udfff')throw 'raw expanded identity';
"#);
    attributes(&mut p).remove(1);
    run(&mut d,&mut f,&mut p,"if(body.getAttributeNS('urn:x','Case')!=='second')throw 'first current matching native attribute';");
    attributes(&mut p).clear();
    run(&mut d,&mut f,&mut p,"if(body.hasAttributeNS(null,'plain')||body.getAttributeNS(null,'plain')!==null)throw 'live removal';");
}

#[test]
fn child_namespace_reads_cross_origin_denial_precedes_conversion_and_caller_recovers(){
    let(mut d,mut f,mut p)=fixture();add(&mut p,None,"native".into(),"native".into(),"child value".into());
    run(&mut d,&mut f,&mut p,"var own=w.Function('return document.body.getAttributeNS(null,\"native\");'),foreign=w.Function('node','return Element.prototype.hasAttributeNS.call(node,null,\"id\");'),target=document.getElementById('target');if(own()!=='child value'||foreign(target)!==true)throw 'same origin setup';var calls=0,poison={toString:function(){calls++;return null;}};");
    p.set_location(&crate::navigation::address("https://other-child-namespace.test/",&crate::navigation::Location::home()).unwrap());
    for source in ["has.call(body,poison,poison);","get.call(body,poison,poison);","childHas.call(body,poison,poison);","childGet.call(body,poison,poison);","foreign(target);"]{
        let before=(p.state.retained,p.state.dom_commits,p.state.attributes.len());
        assert_eq!(p.console_eval(&mut d,&mut f,source).errors,1,"{source}");assert!(p.report().contains("same-origin"),"{}",p.report());
        assert_eq!((p.state.retained,p.state.dom_commits,p.state.attributes.len()),before);
        run(&mut d,&mut f,&mut p,"if(calls||own()!=='child value'||has.call(target,null,'id')!==true)throw 'native caller recovery';");
    }
}

#[test]
fn child_namespace_reads_work_copy_deadline_refusals_are_read_only_and_recover(){
    let(mut d,mut f,mut p)=fixture();add(&mut p,None,"native".into(),"native".into(),"child value".into());
    let Value::Host(body)=p.runtime.execute("body",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap()else{panic!("child body")};
    let args=[Value::Null,Value::String("native".into())];let before=format!("{:?}",p.state.blank_frames[0].document.nodes);let state=(p.state.retained,p.state.dom_commits,p.state.attributes.len());
    for refusal in 0..3{
        p.begin_job();match refusal{0=>p.state.host_work=0,1=>p.state.copy_work=0,_=>p.state.execution_deadline=Some(Instant::now())};
        assert!(Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}.get_attribute_ns(body,&args).is_err());
        assert_eq!(format!("{:?}",p.state.blank_frames[0].document.nodes),before);assert_eq!((p.state.retained,p.state.dom_commits,p.state.attributes.len()),state);
        p.state.execution_deadline=None;p.begin_job();
        assert!(matches!(Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}.get_attribute_ns(body,&args).unwrap(),Value::String(ref s) if s=="child value"));
    }
    p.begin_job();p.state.copy_work=0;p.state.retained_limit=p.state.retained;
    assert!(matches!(Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}.has_attribute_ns(body,&args).unwrap(),Value::Bool(true)));
}
