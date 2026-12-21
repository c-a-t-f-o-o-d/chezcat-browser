//! Actual App local-document witness for the native cryptographic UUID API.
use super::*;

struct Fixture(std::path::PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) { let _ = std::fs::remove_file(&self.0); }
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
