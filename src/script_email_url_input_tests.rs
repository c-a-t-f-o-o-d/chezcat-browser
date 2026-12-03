//! End-to-end native email/URL values through real HTMLInputElement bindings.
use super::*;
fn fixture()->(Document,Forms,Page){
    let mut d=crate::html::parse("<body><form id=form action='/send' method=post><input id=email name=email type=email><input id=url name=url type=url><button id=send name=go value=yes>Send</button></form><input id=neighbor value=Neighbor></body>");d.scripting_enabled=true;
    let mut f=Forms::new(&d);let mut p=Page::new();let l=crate::navigation::address("https://inputs.test/start",&crate::navigation::Location::home()).unwrap();p.set_location(&l);p.set_resource_base(&l);assert_eq!(p.start(&mut d,&mut f,&[]).errors,0);(d,f,p)
}
fn run(d:&mut Document,f:&mut Forms,p:&mut Page,s:&str){p.begin_job();p.runtime.execute(s,&mut Bridge{doc:d,forms:f,state:&mut p.state}).unwrap();}
fn node(d:&Document,id:&str)->usize{(0..d.nodes.len()).find(|&n|d.attr(n,"id")==Some(id)).unwrap()}
#[test]
fn email_url_input_live_type_flags_and_sanitization(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var e=document.getElementById('email'),u=document.getElementById('url'),v=e.validity;
if(e.type!=='email'||u.type!=='url'||!v.valid||v.typeMismatch||e.multiple)throw 'native states';
e.value=' \ta@exam\r\nple.test\t ';u.value=' \nhttps://example.test/a\r\n ';
if(e.value!=='a@example.test'||u.value!=='https://example.test/a'||v!==e.validity||v.typeMismatch||u.validity.typeMismatch)throw 'single sanitation';
e.value='not an address';if(!v.typeMismatch||v.valid||e.checkValidity()||e.validationMessage!=='Enter a valid email address: email.')throw 'live mismatch';
e.readOnly=true;if(!v.typeMismatch||!e.checkValidity()||e.validationMessage)throw 'readonly mismatch independent';e.readOnly=false;
e.setCustomValidity('Custom');if(e.validationMessage!=='Custom'||!v.typeMismatch||!v.customError)throw 'custom priority';e.setCustomValidity('');
e.value='';e.required=true;if(!v.valueMissing||v.typeMismatch||v.valid)throw 'required distinct';e.required=false;
for(var url of ['mailto:a@example.test','urn:example:one','file:///C:/document.txt','custom://opaque_host:0/a','https://[2001:db8::1]/']){u.value=url;if(u.validity.typeMismatch||!u.checkValidity())throw 'valid nonfetchable URL '+url;}
u.value='/relative';if(!u.validity.typeMismatch||u.validity.valid||u.validationMessage!=='Enter an absolute URL: url.')throw 'URL mismatch';
"#);
}
#[test]
fn email_url_input_multiple_reflection_mutation_sources_and_individual_patterns(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var e=document.getElementById('email'),P=HTMLInputElement.prototype,a=Object.getOwnPropertyDescriptor(P,'multiple');
if(!a||!a.enumerable||!a.configurable||a.get.name!=='get multiple'||a.set.name!=='set multiple'||a.get.length!==0||a.set.length!==1||Object.hasOwn(e,'multiple'))throw 'canonical multiple';
e.value='a@example.test , b@example.test';if(!e.validity.typeMismatch)throw 'single list';
e.multiple='false';if(e.multiple!==true||e.getAttribute('multiple')!==''||e.value!=='a@example.test,b@example.test'||e.validity.typeMismatch)throw 'multiple presence and sanitation';
e.pattern='.+@example[.]test';if(e.validity.patternMismatch)throw 'per-address pattern';e.value='a@example.test,b@other.test';if(e.validity.typeMismatch||!e.validity.patternMismatch)throw 'independent pattern';e.removeAttribute('pattern');
e.value=' a@example.test , , b@example.test ';if(e.value!=='a@example.test,,b@example.test'||!e.validity.typeMismatch)throw 'empty middle token';
e.value='';if(e.validity.typeMismatch||!e.checkValidity())throw 'empty list';
e.value='a@example.test , b@example.test';e.multiple=false;if(e.multiple||!e.validity.typeMismatch)throw 'single transition';
var attribute=document.createAttribute('multiple');attribute.value='false';e.setAttributeNode(attribute);if(!e.multiple||e.validity.typeMismatch)throw 'actual Attr presence';e.removeAttributeNode(attribute);if(e.multiple||!e.validity.typeMismatch)throw 'Attr removal';
var rawMultiple=document.createAttribute('multiple');rawMultiple.value='\ud800';e.setAttributeNodeNS(rawMultiple);if(!e.multiple||e.validity.typeMismatch||rawMultiple.ownerElement!==e||rawMultiple.value!=='\ud800'||e.getAttribute('multiple')!=='\ud800')throw 'raw Attr presence and preservation';
e.multiple=false;if(e.multiple||rawMultiple.ownerElement!==null||rawMultiple.value!=='\ud800'||!e.validity.typeMismatch)throw 'raw Attr removal and native state';
e.setAttributeNS('urn:other','multiple','');if(e.multiple)throw 'namespace separation';
var watch=new MutationObserver(function(){});watch.observe(e,{attributes:true,attributeOldValue:true,attributeFilter:['multiple']});e.multiple=true;var records=watch.takeRecords();if(records.length!==1||records[0].attributeName!=='multiple'||records[0].oldValue!==null)throw 'native observation';
var bad=false;try{a.get.call({});}catch(x){bad=x instanceof TypeError;}if(!bad)throw 'genuine receiver';
"#);
}
#[test]
fn email_url_input_created_type_default_reset_clone_and_dirty_neighbor(){
    let(mut d,mut f,mut p)=fixture();let n=node(&d,"neighbor");f.controls.get_mut(&n).unwrap().value.cursor=3;f.controls.get_mut(&n).unwrap().value.anchor=1;
    run(&mut d,&mut f,&mut p,r#"
var form=document.getElementById('form'),e=document.getElementById('email');e.defaultValue=' first@example.test ';if(e.value!=='first@example.test'||e.defaultValue!==' first@example.test ')throw 'pristine default';
e.value='edited@example.test';e.defaultValue=' next@example.test ';if(e.value!=='edited@example.test')throw 'dirty default';var copy=e.cloneNode(false);if(copy.type!=='email'||copy.value!=='edited@example.test'||copy.defaultValue!==' next@example.test ')throw 'native clone';copy.value='clone@example.test';if(e.value!=='edited@example.test')throw 'independent clone';form.reset();if(e.value!=='next@example.test')throw 'sanitized reset';
var made=document.createElement('input');made.type='email';made.multiple=true;made.value=' a@example.test , b@example.test ';made.name='created';form.appendChild(made);if(made.value!=='a@example.test,b@example.test'||made.validity.typeMismatch||made.form!==form)throw 'created admission';
made.type='text';made.value=' \nhttps://example.test/path\r\n ';made.type='url';if(made.value!=='https://example.test/path'||made.validity.typeMismatch)throw 'type transition sanitation';
made.type='password';if(made.type!=='password'||made.value!=='https://example.test/path')throw 'shared masked state';made.type='email';if(!made.validity.typeMismatch)throw 'email transition constraints';
"#);assert_eq!((f.controls[&n].value.text(),f.controls[&n].value.cursor,f.controls[&n].value.anchor),("Neighbor".into(),3,1));
}
#[test]
fn email_url_input_request_submit_blocks_invalid_then_serializes_repaired_live_values(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var form=document.getElementById('form'),e=document.getElementById('email'),u=document.getElementById('url'),b=document.getElementById('send'),invalid=0,submitted=0;
e.value='bad';u.value='/relative';form.addEventListener('invalid',function(x){if(!x.isTrusted||x.bubbles||!x.cancelable)throw 'trusted invalid';invalid++;x.preventDefault();},true);
form.onsubmit=function(x){if(!x.isTrusted||x.submitter!==b)throw 'trusted submit';submitted++;};form.requestSubmit(b);if(invalid!==2||submitted!==0)throw 'blocks invalid';
e.multiple=true;e.value=' a@example.test , b@example.test ';u.value='mailto:help@example.test';form.requestSubmit(b);if(invalid!==2||submitted!==1)throw 'repaired submission';
"#);let navigation=p.take_navigation().unwrap();assert_eq!(navigation.target.display(),"https://inputs.test/send");let crate::http::Request::FormPost{body,..}=navigation.request else{panic!("POST")};assert_eq!(body,b"email=a%40example.test%2Cb%40example.test&url=mailto%3Ahelp%40example.test&go=yes");
}
#[test]
fn email_url_input_novalidate_bypasses_submission_only_and_retains_constraint_state(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,r#"
var form=document.getElementById('form'),e=document.getElementById('email'),u=document.getElementById('url'),b=document.getElementById('send'),invalid=0,submitted=0;e.value='bad';u.value='urn:valid';form.noValidate=true;
e.oninvalid=function(x){invalid++;x.preventDefault();};form.onsubmit=function(x){submitted++;x.preventDefault();};form.requestSubmit(b);if(submitted!==1||invalid!==0||!e.validity.typeMismatch||e.checkValidity()||invalid!==1)throw 'bypass only submission';
"#);assert!(p.take_navigation().is_none());
}
#[test]
fn email_url_input_mutation_and_validation_refusal_keep_state_and_recover(){
    let(mut d,mut f,mut p)=fixture();run(&mut d,&mut f,&mut p,"var e=document.getElementById('email');e.value='a@example.test , b@example.test';");let n=node(&d,"email");let before=(format!("{:?}",d.nodes),f.controls[&n].value.text(),f.controls[&n].text_state,p.state.retained,p.state.dom_commits);
    p.begin_job();p.state.copy_work=0;assert!(p.runtime.execute("e.multiple=true;",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).is_err());assert_eq!((format!("{:?}",d.nodes),f.controls[&n].value.text(),f.controls[&n].text_state,p.state.retained,p.state.dom_commits),before);
    run(&mut d,&mut f,&mut p,"e.multiple=true;if(e.value!=='a@example.test,b@example.test'||e.validity.typeMismatch)throw 'mutation recovery';");
    p.begin_job();p.state.host_work=0;assert!(p.runtime.execute("e.checkValidity();",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).is_err());
    run(&mut d,&mut f,&mut p,"if(!e.checkValidity())throw 'validation recovery';var u=document.getElementById('url');u.value='https://é.test/';");
    p.begin_job();let error=p.runtime.execute("u.validity.typeMismatch;",&mut Bridge{doc:&mut d,forms:&mut f,state:&mut p.state}).unwrap_err();assert!(error.contains("IDNA"),"{error}");
    run(&mut d,&mut f,&mut p,"u.value='https://example.test/';if(!u.checkValidity())throw 'URL dependency recovery';");
}
