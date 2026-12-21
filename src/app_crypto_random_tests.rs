//! Actual App local-document witness for the native cryptographic UUID API.
use super::*;

struct Fixture(std::path::PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) { let _ = std::fs::remove_file(&self.0); }
}

#[test]
fn actual_app_local_document_protects_aes_gcm_note() {
    let file = Fixture(std::env::temp_dir().join(format!(
        "chezcat-app-aes-gcm-note-{}.html", std::process::id(),
    )));
    std::fs::write(&file.0, r#"<!doctype html><title>Before protected note</title><body>
<input id=draft value=before><script>
var keyBytes=new Uint8Array(16),iv=new Uint8Array(12),note=new Uint8Array([110,111,116,101]);
crypto.subtle.importKey('raw',keyBytes,{name:'AES-GCM'},false,['encrypt','decrypt'])
.then(function(key){
 if(!(key instanceof CryptoKey)||key.extractable||key.algorithm.name!=='AES-GCM'||key.algorithm.length!==128)throw Error('AES key policy');
 return crypto.subtle.encrypt({name:'AES-GCM',iv:iv},key,note).then(function(sealed){
  return crypto.subtle.decrypt({name:'AES-GCM',iv:iv},key,sealed).then(function(opened){
   var bytes=new Uint8Array(opened);
   if(bytes.length!==4||bytes[0]!==110||bytes[3]!==101)throw Error('AES note mismatch');
   return sealed;
  });
 });
}).then(function(sealed){
 var changed=new Uint8Array(sealed);changed[changed.length-1]^=1;
 return crypto.subtle.importKey('raw',keyBytes,{name:'AES-GCM'},false,['decrypt']).then(function(key){
  return crypto.subtle.decrypt({name:'AES-GCM',iv:iv},key,changed).then(function(){throw Error('Tampered note accepted')},function(e){if(e.name!=='OperationError')throw e;return true});
 });
}).then(function(){
 if(document.getElementById('draft').value!=='before')throw Error('App note control changed');
 document.title='Protected note ready';
});
</script></body>"#).unwrap();
    let mut app=App::new();
    app.resize(640,480);
    app.set_javascript_enabled(true);
    app.open(&file.0);
    assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    assert_eq!(app.document.title,"Protected note ready");
    assert!(app.forms.controls.values().any(|control| control.value.text()=="before"));
}

#[test]
fn actual_app_local_document_refuses_invalid_aes_gcm_keys_and_tags() {
    let file = Fixture(std::env::temp_dir().join(format!(
        "chezcat-app-aes-gcm-policy-{}.html", std::process::id(),
    )));
    std::fs::write(&file.0, r#"<!doctype html><title>Before AES-GCM policy</title><body><script>
var iv=new Uint8Array(12),data=new Uint8Array([1,2,3]);
function refused(p,name){return p.then(function(){throw Error('Forbidden AES-GCM operation')},function(e){if(e.name!==name)throw e;return true});}
var imports=Promise.all([
 refused(crypto.subtle.importKey('raw',new Uint8Array(15),{name:'AES-GCM'},false,['encrypt']),'DataError'),
 refused(crypto.subtle.importKey('raw',new Uint8Array(23),{name:'AES-GCM'},false,['encrypt']),'DataError'),
 refused(crypto.subtle.importKey('jwk',{}, {name:'AES-GCM'},false,['encrypt']),'DataError'),
 refused(crypto.subtle.importKey('raw',new Uint8Array(16),{name:'AES-GCM'},false,['sign']),'SyntaxError')
]);
var keyChecks=crypto.subtle.importKey('raw',new Uint8Array(16),{name:'AES-GCM'},false,['encrypt','decrypt']).then(function(key){
 return Promise.all([
  refused(crypto.subtle.exportKey('raw',key),'InvalidAccessError'),
  refused(crypto.subtle.encrypt({name:'AES-GCM',iv:new Uint8Array(7)},key,data),'OperationError'),
  refused(crypto.subtle.encrypt({name:'AES-GCM',iv:iv,tagLength:64},key,data),'OperationError'),
  refused(crypto.subtle.encrypt({name:'AES-GCM',iv:iv},Object.create(CryptoKey.prototype),data),'TypeError'),
  crypto.subtle.encrypt({name:'AES-GCM',iv:iv,additionalData:new Uint8Array([7])},key,data).then(function(sealed){
   return refused(crypto.subtle.decrypt({name:'AES-GCM',iv:iv,additionalData:new Uint8Array([8])},key,sealed),'OperationError');
  })
 ]);
});
var usages=Promise.all([
 crypto.subtle.importKey('raw',new Uint8Array(16),{name:'AES-GCM'},false,['decrypt']).then(function(key){return refused(crypto.subtle.encrypt({name:'AES-GCM',iv:iv},key,data),'InvalidAccessError')}),
 crypto.subtle.importKey('raw',new Uint8Array(16),{name:'AES-GCM'},false,['encrypt']).then(function(key){return refused(crypto.subtle.decrypt({name:'AES-GCM',iv:iv},key,new Uint8Array(16)),'InvalidAccessError')})
]);
var aes256=crypto.subtle.importKey('raw',new Uint8Array(32),{name:'AES-GCM'},true,['encrypt','decrypt']).then(function(key){
 if(!key.extractable||key.algorithm.length!==256)throw Error('AES-256 key metadata');
 return crypto.subtle.exportKey('raw',key).then(function(raw){
  if(new Uint8Array(raw).length!==32)throw Error('AES-256 raw export');
  return crypto.subtle.encrypt({name:'AES-GCM',iv:iv,additionalData:new Uint8Array([7]),tagLength:128},key,data);
 }).then(function(sealed){return crypto.subtle.decrypt({name:'AES-GCM',iv:iv,additionalData:new Uint8Array([7])},key,sealed)}).then(function(opened){
  var bytes=new Uint8Array(opened);if(bytes.length!==3||bytes[0]!==1||bytes[2]!==3)throw Error('AES-256 AAD round trip');
 });
});
Promise.all([imports,keyChecks,usages,aes256]).then(function(){document.title='AES-GCM policy ready';});
</script></body>"#).unwrap();
    let mut app=App::new();
    app.resize(640,480);
    app.set_javascript_enabled(true);
    app.open(&file.0);
    assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    assert_eq!(app.document.title,"AES-GCM policy ready");
}

#[test]
fn actual_app_local_document_derives_pbkdf2_authentication_key() {
    let file = Fixture(std::env::temp_dir().join(format!(
        "chezcat-app-pbkdf2-{}.html", std::process::id(),
    )));
    std::fs::write(&file.0, r#"<!doctype html><title>Before PBKDF2</title><body>
<input id=draft value=before><script>
crypto.subtle.importKey('raw',new Uint8Array([112,97,115,115,119,111,114,100]),'PBKDF2',false,['deriveBits'])
.then(function(key){return crypto.subtle.deriveBits({name:'PBKDF2',hash:'SHA-256',salt:new Uint8Array([115,97,108,116]),iterations:2},key,256)})
.then(function(bits){return crypto.subtle.importKey('raw',bits,{name:'HMAC',hash:'SHA-256'},false,['sign','verify'])})
.then(function(key){return crypto.subtle.sign('HMAC',key,new Uint8Array([6])).then(function(mac){return crypto.subtle.verify('HMAC',key,mac,new Uint8Array([6]))})})
.then(function(valid){if(!valid||document.getElementById('draft').value!=='before')throw Error('App PBKDF2');document.title='PBKDF2 App ready';});
</script></body>"#).unwrap();
    let mut app=App::new();
    app.resize(640,480);
    app.set_javascript_enabled(true);
    app.open(&file.0);
    assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    assert_eq!(app.document.title,"PBKDF2 App ready");
    assert!(app.forms.controls.values().any(|control| control.value.text()=="before"));
}

#[test]
fn actual_app_local_document_derives_pbkdf2_nonextractable_hmac_key() {
    let file = Fixture(std::env::temp_dir().join(format!(
        "chezcat-app-pbkdf2-key-{}.html", std::process::id(),
    )));
    std::fs::write(&file.0, r#"<!doctype html><title>Before PBKDF2 deriveKey</title><body>
<input id=draft value=before><script>
crypto.subtle.importKey('raw',new Uint8Array([112,97,115,115,119,111,114,100]),'PBKDF2',false,['deriveKey'])
.then(function(base){return crypto.subtle.deriveKey({name:'PBKDF2',hash:'SHA-256',salt:new Uint8Array([115,97,108,116]),iterations:2},base,{name:'HMAC',hash:'SHA-256',length:256},false,['sign','verify'])})
.then(function(key){
 if(!(key instanceof CryptoKey)||key.extractable||key.algorithm.name!=='HMAC'||key.algorithm.length!==256||key.usages.join(',')!=='sign,verify')throw Error('App derived key policy');
 return crypto.subtle.sign('HMAC',key,new Uint8Array([6])).then(function(mac){
  var bytes=new Uint8Array(mac),hex='';for(var i=0;i<bytes.length;i++)hex+=('0'+bytes[i].toString(16)).slice(-2);
  if(hex!=='99cd9022782c6cc5d3c53c7e74ce70badea9cdb2284e8fc1f6823e945040ed05')throw Error('Independent PBKDF2 HMAC vector');
  return crypto.subtle.verify('HMAC',key,mac,new Uint8Array([6]));
 });
}).then(function(valid){
 if(!valid||document.getElementById('draft').value!=='before')throw Error('App derived authentication');
 document.title='PBKDF2 deriveKey App ready';
});
</script></body>"#).unwrap();
    let mut app=App::new();
    app.resize(640,480);
    app.set_javascript_enabled(true);
    app.open(&file.0);
    assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    assert_eq!(app.document.title,"PBKDF2 deriveKey App ready");
    assert!(app.forms.controls.values().any(|control| control.value.text()=="before"));
}

#[test]
fn actual_app_local_document_refuses_invalid_pbkdf2_derived_keys() {
    let file = Fixture(std::env::temp_dir().join(format!(
        "chezcat-app-pbkdf2-key-policy-{}.html", std::process::id(),
    )));
    std::fs::write(&file.0, r#"<!doctype html><title>Before PBKDF2 policy</title><body><script>
var password=new Uint8Array([112,97,115,115,119,111,114,100]);
var params={name:'PBKDF2',hash:'SHA-256',salt:new Uint8Array([115,97,108,116]),iterations:2};
var hmac={name:'HMAC',hash:'SHA-256',length:256};
function refused(p,name){return p.then(function(){throw Error('Forbidden PBKDF2 deriveKey operation')},function(e){if(e.name!==name)throw e;return true});}
var wrongAuthority=crypto.subtle.importKey('raw',password,'PBKDF2',false,['deriveBits']).then(function(key){
 return refused(crypto.subtle.deriveKey(params,key,hmac,false,['sign']),'InvalidAccessError');
});
var policies=crypto.subtle.importKey('raw',password,'PBKDF2',false,['deriveKey']).then(function(key){
 return Promise.all([
  refused(crypto.subtle.deriveBits(params,key,256),'InvalidAccessError'),
  refused(crypto.subtle.exportKey('raw',key),'InvalidAccessError'),
  refused(crypto.subtle.deriveKey({name:'PBKDF2',hash:'SHA-256',salt:new Uint8Array([1]),iterations:0},key,hmac,false,['sign']),'OperationError'),
  refused(crypto.subtle.deriveKey(params,key,{name:'HMAC',hash:'SHA-256',length:7},false,['sign']),'OperationError'),
  refused(crypto.subtle.deriveKey(params,key,{name:'HMAC',hash:'SHA-1',length:256},false,['sign']),'NotSupportedError'),
  refused(crypto.subtle.deriveKey(params,key,{name:'AES-GCM',length:256},false,['encrypt']),'SyntaxError'),
  crypto.subtle.deriveKey(params,key,hmac,false,['sign']).then(function(derived){
   if(derived.extractable||derived.usages.join(',')!=='sign')throw Error('Derived authority');
   return refused(crypto.subtle.exportKey('raw',derived),'InvalidAccessError');
  })
 ]);
});
Promise.all([wrongAuthority,policies]).then(function(){document.title='PBKDF2 policy ready';});
</script></body>"#).unwrap();
    let mut app=App::new();
    app.resize(640,480);
    app.set_javascript_enabled(true);
    app.open(&file.0);
    assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    assert_eq!(app.document.title,"PBKDF2 policy ready");
}

#[test]
fn actual_app_local_document_derives_nonextractable_hmac_key() {
    let file = Fixture(std::env::temp_dir().join(format!(
        "chezcat-app-hkdf-key-{}.html", std::process::id(),
    )));
    std::fs::write(&file.0, r#"<!doctype html><title>Before deriveKey</title><body>
<input id=draft value=before><script>
crypto.subtle.importKey('raw',new Uint8Array([1,2,3]),'HKDF',false,['deriveKey'])
.then(function(base){return crypto.subtle.deriveKey({name:'HKDF',hash:'SHA-256',salt:new Uint8Array([4]),info:new Uint8Array([5])},base,{name:'HMAC',hash:'SHA-256',length:256},false,['sign','verify'])})
.then(function(key){
 if(key.extractable||key.algorithm.length!==256)throw Error('App derived key policy');
 return crypto.subtle.sign('HMAC',key,new Uint8Array([6])).then(function(mac){return crypto.subtle.verify('HMAC',key,mac,new Uint8Array([6]))});
}).then(function(valid){
 if(!valid||document.getElementById('draft').value!=='before')throw Error('App derived authentication');
 document.title='HKDF deriveKey App ready';
});
</script></body>"#).unwrap();
    let mut app=App::new();
    app.resize(640,480);
    app.set_javascript_enabled(true);
    app.open(&file.0);
    assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    assert_eq!(app.document.title,"HKDF deriveKey App ready");
    assert!(app.forms.controls.values().any(|control| control.value.text()=="before"));
}

#[test]
fn actual_app_local_document_derives_hkdf_authentication_key() {
    let file = Fixture(std::env::temp_dir().join(format!(
        "chezcat-app-hkdf-{}.html", std::process::id(),
    )));
    std::fs::write(&file.0, r#"<!doctype html><title>Before HKDF</title><body>
<input id=draft value=before><script>
crypto.subtle.importKey('raw',new Uint8Array([1,2,3]),'HKDF',false,['deriveBits'])
.then(function(key){return crypto.subtle.deriveBits({name:'HKDF',hash:'SHA-256',salt:new Uint8Array([4]),info:new Uint8Array([5])},key,256)})
.then(function(bits){return crypto.subtle.importKey('raw',bits,{name:'HMAC',hash:'SHA-256'},false,['sign'])})
.then(function(key){return crypto.subtle.sign('HMAC',key,new Uint8Array([6]))})
.then(function(mac){
 if(new Uint8Array(mac).length!==32||document.getElementById('draft').value!=='before')throw Error('App HKDF');
 document.title='HKDF App ready';
});
</script></body>"#).unwrap();
    let mut app=App::new();
    app.resize(640,480);
    app.set_javascript_enabled(true);
    app.open(&file.0);
    assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    assert_eq!(app.document.title,"HKDF App ready");
    assert!(app.forms.controls.values().any(|control| control.value.text()=="before"));
}

#[test]
fn actual_app_local_document_persists_hmac_jwk() {
    let file = Fixture(std::env::temp_dir().join(format!(
        "chezcat-app-jwk-{}.html", std::process::id(),
    )));
    std::fs::write(&file.0, r#"<!doctype html><title>Before JWK</title><body>
<input id=draft value=before><script>
crypto.subtle.generateKey({name:'HMAC',hash:'SHA-256',length:256},true,['sign'])
.then(function(key){return crypto.subtle.exportKey('jwk',key)})
.then(function(jwk){return crypto.subtle.importKey('jwk',jwk,{name:'HMAC',hash:'SHA-256'},false,['sign'])})
.then(function(restored){return crypto.subtle.sign('HMAC',restored,new Uint8Array([1]))})
.then(function(mac){
  if(new Uint8Array(mac).length!==32||document.getElementById('draft').value!=='before')throw Error('App JWK');
  document.title='JWK App ready';
});
</script></body>"#).unwrap();
    let mut app=App::new();
    app.resize(640,480);
    app.set_javascript_enabled(true);
    app.open(&file.0);
    assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    assert_eq!(app.document.title,"JWK App ready");
    assert!(app.forms.controls.values().any(|control| control.value.text()=="before"));
}

#[test]
fn actual_app_local_document_generates_and_exports_hmac_key() {
    let file = Fixture(std::env::temp_dir().join(format!(
        "chezcat-app-key-lifecycle-{}.html", std::process::id(),
    )));
    std::fs::write(&file.0, r#"<!doctype html><title>Before lifecycle</title><body>
<input id=draft value=before><script>
crypto.subtle.generateKey({name:'HMAC',hash:'SHA-256',length:256},true,['sign'])
.then(function(key){return crypto.subtle.exportKey('raw',key)})
.then(function(raw){
  if(new Uint8Array(raw).length!==32||document.getElementById('draft').value!=='before')throw Error('App key lifecycle');
  document.title='Key lifecycle App ready';
});
</script></body>"#).unwrap();
    let mut app=App::new();
    app.resize(640,480);
    app.set_javascript_enabled(true);
    app.open(&file.0);
    assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    assert_eq!(app.document.title,"Key lifecycle App ready");
    assert!(app.forms.controls.values().any(|control| control.value.text()=="before"));
}

#[test]
fn actual_app_local_document_recognizes_hmac_crypto_key() {
    let file = Fixture(std::env::temp_dir().join(format!(
        "chezcat-app-crypto-key-{}.html", std::process::id(),
    )));
    std::fs::write(&file.0, r#"<!doctype html><title>Before key</title><body>
<input id=draft value=before><script>
crypto.subtle.importKey('raw',new Uint8Array([11]),{name:'HMAC',hash:'SHA-256'},false,['sign','verify'])
.then(function(key){
  if(typeof CryptoKey!=='function'||!(key instanceof CryptoKey))throw 'CryptoKey brand';
  return crypto.subtle.sign('HMAC',key,new Uint8Array([1]));
}).then(function(tag){
  if(new Uint8Array(tag).length!==32||document.getElementById('draft').value!=='before')throw 'CryptoKey App';
  document.title='CryptoKey App ready';
});
</script></body>"#).unwrap();
    let mut app=App::new();
    app.resize(640,480);
    app.set_javascript_enabled(true);
    app.open(&file.0);
    assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    assert_eq!(app.document.title,"CryptoKey App ready");
    assert!(app.forms.controls.values().any(|control| control.value.text()=="before"));
}

#[test]
fn actual_app_local_document_authenticates_hmac_payload() {
    let file = Fixture(std::env::temp_dir().join(format!(
        "chezcat-app-crypto-hmac-{}.html", std::process::id(),
    )));
    std::fs::write(&file.0, r#"<!doctype html><title>Before MAC</title><body>
<input id=draft value=before><script>
var keyBytes=new Uint8Array(20);keyBytes.fill(11);
var message=new Uint8Array([72,105,32,84,104,101,114,101]);
crypto.subtle.importKey('raw',keyBytes,{name:'HMAC',hash:'SHA-256'},false,['sign','verify']).then(function(key){
  return crypto.subtle.sign('HMAC',key,message).then(function(mac){
    return crypto.subtle.verify('HMAC',key,mac,message).then(function(valid){
      if(!valid||document.getElementById('draft').value!=='before')throw 'actual App HMAC';
      document.title='HMAC App ready';
    });
  });
});
</script></body>"#).unwrap();
    let mut app=App::new();
    app.resize(640,480);
    app.set_javascript_enabled(true);
    app.open(&file.0);
    assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    assert_eq!(app.document.title,"HMAC App ready");
    assert!(app.forms.controls.values().any(|control| control.value.text()=="before"));
}

#[test]
fn actual_app_local_document_hashes_bytes_with_subtle_digest() {
    let file = Fixture(std::env::temp_dir().join(format!(
        "chezcat-app-crypto-digest-{}.html", std::process::id(),
    )));
    std::fs::write(&file.0, r#"<!doctype html><title>Before digest</title><body>
<input id=draft value=before><script>
crypto.subtle.digest('SHA-256',new Uint8Array([97,98,99])).then(function(buffer){
  var bytes=new Uint8Array(buffer);
  if(bytes.length!==32||bytes[0]!==186||bytes[1]!==120||
     document.getElementById('draft').value!=='before')throw 'actual App digest';
  document.title='Digest App ready';
});
</script></body>"#).unwrap();
    let mut app=App::new();
    app.resize(640,480);
    app.set_javascript_enabled(true);
    app.open(&file.0);
    assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    assert_eq!(app.document.title,"Digest App ready");
    assert!(app.forms.controls.values().any(|control| control.value.text()=="before"));
}

#[test]
fn actual_app_local_document_uses_secure_os_random_uuid_without_editing_form() {
    let file = Fixture(std::env::temp_dir().join(format!(
        "chezcat-app-crypto-uuid-{}.html", std::process::id(),
    )));
    std::fs::write(&file.0, r#"<!doctype html><title>Before UUID</title><body>
<input id=draft value=before><script>
var one=crypto.randomUUID(),two=window.crypto.randomUUID();
if(one===two||one.length!==36||one[14]!=='4'||'89ab'.indexOf(one[19])<0||
   document.getElementById('draft').value!=='before')throw 'actual App UUID';
document.title='UUID App ready';
</script></body>"#).unwrap();
    let mut app=App::new();
    app.resize(640,480);
    app.set_javascript_enabled(true);
    app.open(&file.0);
    assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    assert_eq!(app.document.title,"UUID App ready");
    assert!(app.forms.controls.values().any(|control| control.value.text()=="before"));
}

#[test]
fn actual_app_local_document_uses_os_random_typed_view_without_editing_form() {
    let file = Fixture(std::env::temp_dir().join(format!(
        "chezcat-app-crypto-random-values-{}.html", std::process::id(),
    )));
    std::fs::write(&file.0, r#"<!doctype html><title>Before random values</title><body>
<input id=draft value=before><script>
var bytes=new Uint8Array(16),out=crypto.getRandomValues(bytes);
if(out!==bytes||!Array.from(bytes).some(function(x){return x!==0})||
   document.getElementById('draft').value!=='before')throw 'actual App random values';
document.title='Random values App ready';
</script></body>"#).unwrap();
    let mut app=App::new();
    app.resize(640,480);
    app.set_javascript_enabled(true);
    app.open(&file.0);
    assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    assert_eq!(app.document.title,"Random values App ready");
    assert!(app.forms.controls.values().any(|control| control.value.text()=="before"));
}

#[test]
fn actual_app_local_document_generates_aes_gcm_note() {
    let file = Fixture(std::env::temp_dir().join(format!(
        "chezcat-app-aes-gcm-generated-{}.html", std::process::id(),
    )));
    std::fs::write(&file.0, r#"<!doctype html><title>Before generated note</title><body>
<input id=draft value=before><script>
var iv=new Uint8Array(12),note=new Uint8Array([110,111,116,101]);
crypto.subtle.generateKey({name:'AES-GCM',length:128},false,['encrypt','decrypt'])
.then(function(key){
 if(!(key instanceof CryptoKey)||key.extractable||key.algorithm.name!=='AES-GCM'||key.algorithm.length!==128)throw Error('Generated key policy');
 return crypto.subtle.encrypt({name:'AES-GCM',iv:iv},key,note).then(function(sealed){
  return crypto.subtle.decrypt({name:'AES-GCM',iv:iv},key,sealed);
 });
}).then(function(opened){
 var bytes=new Uint8Array(opened);
 if(bytes.length!==4||bytes[0]!==110||bytes[3]!==101)throw Error('Generated note mismatch');
 if(document.getElementById('draft').value!=='before')throw Error('App note control changed');
 document.title='Generated note ready';
});
</script></body>"#).unwrap();
    let mut app=App::new();
    app.resize(640,480);
    app.set_javascript_enabled(true);
    app.open(&file.0);
    assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    assert_eq!(app.document.title,"Generated note ready");
    assert!(app.forms.controls.values().any(|control| control.value.text()=="before"));
}

#[test]
fn actual_app_local_document_checks_generated_aes_gcm_key_policy() {
    let file = Fixture(std::env::temp_dir().join(format!(
        "chezcat-app-aes-gcm-generated-policy-{}.html", std::process::id(),
    )));
    std::fs::write(&file.0, r#"<!doctype html><title>Before generated key policy</title><body><script>
function refused(p,name){return p.then(function(){throw Error('Forbidden generated key operation')},function(e){if(e.name!==name)throw e;return true});}
var invalid=Promise.all([
 refused(crypto.subtle.generateKey({name:'AES-GCM',length:0},false,['encrypt']),'OperationError'),
 refused(crypto.subtle.generateKey({name:'AES-GCM',length:191},false,['encrypt']),'OperationError'),
 refused(crypto.subtle.generateKey({name:'AES-GCM',length:512},false,['encrypt']),'OperationError'),
 refused(crypto.subtle.generateKey({name:'AES-GCM',length:128},false,['sign']),'SyntaxError'),
 refused(crypto.subtle.generateKey({name:'AES-GCM',length:128},false,['encrypt','encrypt']),'SyntaxError'),
 refused(crypto.subtle.generateKey({name:'AES-GCM',length:128},false,[]),'SyntaxError')
]);
var protectedKey=crypto.subtle.generateKey({name:'AES-GCM',length:128},false,['decrypt']).then(function(key){
 if(key.usages.join(',')!=='decrypt'||key.extractable)throw Error('Generated key authority');
 return refused(crypto.subtle.exportKey('raw',key),'InvalidAccessError');
});
var generated=Promise.all([
 crypto.subtle.generateKey({name:'AES-GCM',length:256},true,['encrypt']),
 crypto.subtle.generateKey({name:'AES-GCM',length:256},true,['encrypt'])
]).then(function(keys){
 if(keys[0].algorithm.length!==256||keys[0].usages.join(',')!=='encrypt')throw Error('Generated key metadata');
 return Promise.all([crypto.subtle.exportKey('raw',keys[0]),crypto.subtle.exportKey('raw',keys[1])]);
}).then(function(raw){
 var a=new Uint8Array(raw[0]),b=new Uint8Array(raw[1]),different=false,nonzero=false;
 if(a.length!==32||b.length!==32)throw Error('Generated raw key length');
 for(var i=0;i<a.length;i++){if(a[i]!==b[i])different=true;if(a[i]!==0)nonzero=true;}
 if(!different||!nonzero)throw Error('Generated keys lack random variation');
});
Promise.all([invalid,protectedKey,generated]).then(function(){document.title='Generated key policy ready';});
</script></body>"#).unwrap();
    let mut app=App::new();
    app.resize(640,480);
    app.set_javascript_enabled(true);
    app.open(&file.0);
    assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    assert_eq!(app.document.title,"Generated key policy ready");
}

#[test]
fn actual_app_local_document_protects_aes_192_gcm_note() {
    let file = Fixture(std::env::temp_dir().join(format!(
        "chezcat-app-aes-192-gcm-note-{}.html", std::process::id(),
    )));
    std::fs::write(&file.0, r#"<!doctype html><title>Before AES-192 note</title><body>
<input id=draft value=before><script>
var iv=new Uint8Array(12),note=new Uint8Array([110,111,116,101]),raw=new Uint8Array(24);
function protect(key){
 if(!(key instanceof CryptoKey)||key.extractable||key.algorithm.name!=='AES-GCM'||key.algorithm.length!==192)throw Error('AES-192 key policy');
 return crypto.subtle.encrypt({name:'AES-GCM',iv:iv},key,note).then(function(sealed){
  return crypto.subtle.decrypt({name:'AES-GCM',iv:iv},key,sealed).then(function(opened){
   var bytes=new Uint8Array(opened);if(bytes.length!==4||bytes[0]!==110||bytes[3]!==101)throw Error('AES-192 note mismatch');
   var changed=new Uint8Array(sealed);changed[changed.length-1]^=1;
   return crypto.subtle.decrypt({name:'AES-GCM',iv:iv},key,changed).then(function(){throw Error('Tampered AES-192 accepted')},function(e){if(e.name!=='OperationError')throw e;return true});
  });
 });
}
Promise.all([
 crypto.subtle.importKey('raw',raw,{name:'AES-GCM'},false,['encrypt','decrypt']).then(protect),
 crypto.subtle.generateKey({name:'AES-GCM',length:192},false,['encrypt','decrypt']).then(protect)
]).then(function(){
 if(document.getElementById('draft').value!=='before')throw Error('App note control changed');
 document.title='AES-192 note ready';
});
</script></body>"#).unwrap();
    let mut app=App::new();
    app.resize(640,480);
    app.set_javascript_enabled(true);
    app.open(&file.0);
    assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    assert_eq!(app.document.title,"AES-192 note ready");
    assert!(app.forms.controls.values().any(|control| control.value.text()=="before"));
}

#[test]
fn actual_app_local_document_round_trips_aes_gcm_jwk() {
    let file = Fixture(std::env::temp_dir().join(format!(
        "chezcat-app-aes-gcm-jwk-{}.html", std::process::id(),
    )));
    std::fs::write(&file.0, r#"<!doctype html><title>Before AES JWK</title><body>
<input id=draft value=before><script>
var iv=new Uint8Array(12),note=new Uint8Array([110,111,116,101]);
crypto.subtle.generateKey({name:'AES-GCM',length:192},true,['encrypt','decrypt']).then(function(key){
 return crypto.subtle.exportKey('jwk',key);
}).then(function(jwk){
 if(jwk.kty!=='oct'||jwk.alg!=='A192GCM'||jwk.use!==undefined||jwk.ext!==true||jwk.key_ops.join(',')!=='encrypt,decrypt')throw Error('AES JWK metadata');
 return crypto.subtle.importKey('jwk',jwk,{name:'AES-GCM'},false,['encrypt','decrypt']);
}).then(function(key){
 if(!(key instanceof CryptoKey)||key.extractable||key.algorithm.length!==192)throw Error('Imported AES JWK policy');
 return crypto.subtle.encrypt({name:'AES-GCM',iv:iv},key,note).then(function(sealed){
  return crypto.subtle.decrypt({name:'AES-GCM',iv:iv},key,sealed);
 });
}).then(function(opened){
 var bytes=new Uint8Array(opened);
 if(bytes.length!==4||bytes[0]!==110||bytes[3]!==101)throw Error('AES JWK note mismatch');
 if(document.getElementById('draft').value!=='before')throw Error('App control changed');
 document.title='AES JWK ready';
});
</script></body>"#).unwrap();
    let mut app=App::new();
    app.resize(640,480);
    app.set_javascript_enabled(true);
    app.open(&file.0);
    assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    assert_eq!(app.document.title,"AES JWK ready");
    assert!(app.forms.controls.values().any(|control| control.value.text()=="before"));
}

#[test]
fn actual_app_local_document_refuses_invalid_aes_gcm_jwk() {
    let file = Fixture(std::env::temp_dir().join(format!(
        "chezcat-app-aes-gcm-jwk-policy-{}.html", std::process::id(),
    )));
    std::fs::write(&file.0, r#"<!doctype html><title>Before AES JWK policy</title><body><script>
var raw=new Uint8Array(16),base={kty:'oct',k:'AAAAAAAAAAAAAAAAAAAAAA',alg:'A128GCM',use:'enc',key_ops:['encrypt','decrypt'],ext:true};
function change(name,value){var out={kty:base.kty,k:base.k,alg:base.alg,use:base.use,key_ops:base.key_ops,ext:base.ext};out[name]=value;return out;}
function refused(p,name){return p.then(function(){throw Error('Invalid AES JWK accepted')},function(e){if(e.name!==name)throw e;return true});}
var bad=Promise.all([
 refused(crypto.subtle.importKey('jwk',change('kty','RSA'),{name:'AES-GCM'},false,['encrypt']),'DataError'),
 refused(crypto.subtle.importKey('jwk',change('alg','A256GCM'),{name:'AES-GCM'},false,['encrypt']),'DataError'),
 refused(crypto.subtle.importKey('jwk',change('use','sig'),{name:'AES-GCM'},false,['encrypt']),'DataError'),
 refused(crypto.subtle.importKey('jwk',change('key_ops',['encrypt']),{name:'AES-GCM'},false,['decrypt']),'DataError'),
 refused(crypto.subtle.importKey('jwk',change('key_ops',['encrypt','encrypt']),{name:'AES-GCM'},false,['encrypt']),'DataError'),
 refused(crypto.subtle.importKey('jwk',change('ext',false),{name:'AES-GCM'},true,['encrypt']),'DataError'),
 refused(crypto.subtle.importKey('jwk',change('k','AAAAAAAAAAAAAAAAAAAAAB'),{name:'AES-GCM'},false,['encrypt']),'DataError'),
 refused(crypto.subtle.importKey('jwk',change('k','AAAAAAAAAAAAAAAAAAAAAA='),{name:'AES-GCM'},false,['encrypt']),'DataError'),
 refused(crypto.subtle.importKey('jwk',change('k','AAAAAAAAAAAAAAAAAAAA'),{name:'AES-GCM'},false,['encrypt']),'DataError')
]);
var protectedKey=crypto.subtle.importKey('raw',raw,{name:'AES-GCM'},false,['encrypt']).then(function(key){return refused(crypto.subtle.exportKey('jwk',key),'InvalidAccessError')});
var permitted=crypto.subtle.importKey('jwk',change('key_ops',['encrypt','decrypt','wrapKey']),{name:'AES-GCM'},false,['encrypt']).then(function(key){if(key.usages.join(',')!=='encrypt')throw Error('JWK excess authority');});
var canonical=crypto.subtle.importKey('raw',raw,{name:'AES-GCM'},true,['encrypt']).then(function(key){return crypto.subtle.exportKey('jwk',key)}).then(function(jwk){
 if(jwk.k!=='AAAAAAAAAAAAAAAAAAAAAA'||jwk.alg!=='A128GCM'||jwk.key_ops.join(',')!=='encrypt')throw Error('Noncanonical AES JWK export');
});
Promise.all([bad,protectedKey,permitted,canonical]).then(function(){document.title='AES JWK policy ready';});
</script></body>"#).unwrap();
    let mut app=App::new();
    app.resize(640,480);
    app.set_javascript_enabled(true);
    app.open(&file.0);
    assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    assert_eq!(app.document.title,"AES JWK policy ready");
}

#[test]
fn actual_app_local_document_round_trips_variable_aes_gcm_tag() {
    let file = Fixture(std::env::temp_dir().join(format!(
        "chezcat-app-aes-gcm-variable-tag-{}.html", std::process::id(),
    )));
    std::fs::write(&file.0, r#"<!doctype html><title>Before AES tag</title><body><script>
var iv=new Uint8Array(12),data=new Uint8Array([110,111,116,101]);
function refused(p){return p.then(function(){throw Error('Invalid AES tag accepted')},function(e){if(e.name!=='OperationError')throw e;return true});}
crypto.subtle.importKey('raw',new Uint8Array(16),{name:'AES-GCM'},false,['encrypt','decrypt']).then(function(key){
 function check(bits){return crypto.subtle.encrypt({name:'AES-GCM',iv:iv,tagLength:bits},key,data).then(function(sealed){
  var bytes=new Uint8Array(sealed);
  if(bytes.length!==4+bits/8)throw Error('AES tag length');
  var changed=new Uint8Array(bytes);changed[changed.length-1]^=1;
  return Promise.all([
   crypto.subtle.decrypt({name:'AES-GCM',iv:iv,tagLength:bits},key,sealed).then(function(opened){var plain=new Uint8Array(opened);if(plain.length!==4||plain[0]!==110||plain[3]!==101)throw Error('AES tag round trip')}),
   refused(crypto.subtle.decrypt({name:'AES-GCM',iv:iv,tagLength:bits},key,changed)),
   refused(crypto.subtle.decrypt({name:'AES-GCM',iv:iv,tagLength:bits},key,new Uint8Array(bits/8-1)))
  ]);
 });}
 return Promise.all([check(96),check(104),check(112),check(120),refused(crypto.subtle.encrypt({name:'AES-GCM',iv:iv,tagLength:64},key,data))]);
}).then(function(){document.title='AES tag ready';});
</script></body>"#).unwrap();
    let mut app=App::new();
    app.resize(640,480);
    app.set_javascript_enabled(true);
    app.open(&file.0);
    assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    assert_eq!(app.document.title,"AES tag ready");
}

#[test]
fn actual_app_local_document_round_trips_eight_byte_aes_gcm_iv() {
    let file = Fixture(std::env::temp_dir().join(format!(
        "chezcat-app-aes-gcm-eight-iv-{}.html", std::process::id(),
    )));
    std::fs::write(&file.0, r#"<!doctype html><title>Before AES IV</title><body><script>
var iv=new Uint8Array(8),data=new Uint8Array([110,111,116,101]);
crypto.subtle.importKey('raw',new Uint8Array(16),{name:'AES-GCM'},false,['encrypt','decrypt']).then(function(key){
 return crypto.subtle.encrypt({name:'AES-GCM',iv:iv},key,data).then(function(sealed){
  return crypto.subtle.decrypt({name:'AES-GCM',iv:iv},key,sealed);
 });
}).then(function(opened){var bytes=new Uint8Array(opened);
 if(bytes.length!==4||bytes[0]!==110||bytes[3]!==101)throw Error('AES IV round trip');
 document.title='AES IV ready';
});
</script></body>"#).unwrap();
    let mut app=App::new();
    app.resize(640,480);
    app.set_javascript_enabled(true);
    app.open(&file.0);
    assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    assert_eq!(app.document.title,"AES IV ready");
}

#[test]
fn actual_app_local_document_derives_protected_aes_gcm_key() {
    let file = Fixture(std::env::temp_dir().join(format!(
        "chezcat-app-aes-derived-key-{}.html", std::process::id(),
    )));
    std::fs::write(&file.0, r#"<!doctype html><title>Before AES derived note</title><body>
<input id=draft value=before><script>
var password=new Uint8Array([112,97,115,115,119,111,114,100]);
var params={name:'PBKDF2',hash:'SHA-256',salt:new Uint8Array([115,97,108,116]),iterations:2};
var target={name:'AES-GCM',length:256},iv=new Uint8Array(12),note=new Uint8Array([110,111,116,101]);
crypto.subtle.importKey('raw',password,'PBKDF2',false,['deriveKey'])
.then(function(base){return crypto.subtle.deriveKey(params,base,target,false,['encrypt','decrypt'])})
.then(function(key){
 if(!(key instanceof CryptoKey)||key.extractable||key.algorithm.name!=='AES-GCM'||key.algorithm.length!==256||key.usages.join(',')!=='encrypt,decrypt')throw Error('Derived AES key policy');
 return crypto.subtle.encrypt({name:'AES-GCM',iv:iv},key,note).then(function(sealed){
  return crypto.subtle.decrypt({name:'AES-GCM',iv:iv},key,sealed).then(function(opened){
   var bytes=new Uint8Array(opened);if(bytes.length!==4||bytes[0]!==110||bytes[3]!==101)throw Error('Derived AES note');
   return sealed;
  });
 });
}).then(function(){
 if(document.getElementById('draft').value!=='before')throw Error('App control changed');
 document.title='AES derived App ready';
});
</script></body>"#).unwrap();
    let mut app=App::new();
    app.resize(640,480);
    app.set_javascript_enabled(true);
    app.open(&file.0);
    assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    assert_eq!(app.document.title,"AES derived App ready");
    assert!(app.forms.controls.values().any(|control| control.value.text()=="before"));
}

#[test]
fn actual_app_local_document_round_trips_twenty_byte_aes_gcm_iv() {
    let file = Fixture(std::env::temp_dir().join(format!(
        "chezcat-app-aes-gcm-twenty-iv-{}.html", std::process::id(),
    )));
    std::fs::write(&file.0, r#"<!doctype html><title>Before AES IV</title><body><script>
var iv=new Uint8Array(20),data=new Uint8Array([110,111,116,101]);
crypto.subtle.importKey('raw',new Uint8Array(16),{name:'AES-GCM'},false,['encrypt','decrypt']).then(function(key){
 return crypto.subtle.encrypt({name:'AES-GCM',iv:iv},key,data).then(function(sealed){
  return crypto.subtle.decrypt({name:'AES-GCM',iv:iv},key,sealed);
 });
}).then(function(opened){var bytes=new Uint8Array(opened);
 if(bytes.length!==4||bytes[0]!==110||bytes[3]!==101)throw Error('AES IV round trip');
 document.title='AES IV ready';
});
</script></body>"#).unwrap();
    let mut app=App::new();
    app.resize(640,480);
    app.set_javascript_enabled(true);
    app.open(&file.0);
    assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    assert_eq!(app.document.title,"AES IV ready");
}

#[test]
fn actual_app_local_document_wraps_protected_aes_gcm_key() {
    let file = Fixture(std::env::temp_dir().join(format!(
        "chezcat-app-aes-raw-wrap-{}.html", std::process::id(),
    )));
    std::fs::write(&file.0, r#"<!doctype html><title>Before AES key wrap</title><body>
<input id=draft value=before><script>
var contentBytes=new Uint8Array(16),wrapBytes=new Uint8Array(32),iv=new Uint8Array(12),note=new Uint8Array([110,111,116,101]);
if(typeof crypto.subtle.wrapKey==='function'&&typeof crypto.subtle.unwrapKey==='function'){
 Promise.all([
  crypto.subtle.importKey('raw',contentBytes,{name:'AES-GCM'},true,['encrypt','decrypt']),
  crypto.subtle.importKey('raw',wrapBytes,{name:'AES-GCM'},false,['wrapKey','unwrapKey'])
 ]).then(function(keys){
  var content=keys[0],wrapper=keys[1];
  return crypto.subtle.wrapKey('raw',content,wrapper,{name:'AES-GCM',iv:iv}).then(function(wrapped){
   return crypto.subtle.unwrapKey('raw',wrapped,wrapper,{name:'AES-GCM',iv:iv},{name:'AES-GCM'},false,['encrypt','decrypt']);
  });
 }).then(function(unwrapped){
  if(!(unwrapped instanceof CryptoKey)||unwrapped.extractable||unwrapped.algorithm.length!==128||unwrapped.usages.join(',')!=='encrypt,decrypt')throw Error('Unwrapped key policy');
  return crypto.subtle.encrypt({name:'AES-GCM',iv:iv},unwrapped,note).then(function(sealed){
   return crypto.subtle.decrypt({name:'AES-GCM',iv:iv},unwrapped,sealed);
  });
 }).then(function(opened){
  var bytes=new Uint8Array(opened);if(bytes.length!==4||bytes[0]!==110||bytes[3]!==101)throw Error('Unwrapped note mismatch');
  if(document.getElementById('draft').value!=='before')throw Error('App control changed');
  document.title='AES key wrap App ready';
 });
}
</script></body>"#).unwrap();
    let mut app=App::new();
    app.resize(640,480);
    app.set_javascript_enabled(true);
    app.open(&file.0);
    assert!(!app.failed&&!app.is_loading(),"{}",app.status);
    assert_eq!(app.scripting.as_ref().unwrap().error_count(),0,"{}",app.scripting.as_ref().unwrap().report());
    assert_eq!(app.document.title,"AES key wrap App ready");
    assert!(app.forms.controls.values().any(|control| control.value.text()=="before"));
}
