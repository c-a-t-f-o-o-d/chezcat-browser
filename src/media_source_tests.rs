use crate::{forms::Forms, html, scripting::Page};

#[test]
fn media_source_has_closed_identity_and_truthful_unsupported_formats() {
    let mut document=html::parse("<html><body><video></video></body></html>");
    document.scripting_enabled=true;
    let mut forms=Forms::new(&document);
    let mut page=Page::for_test();
    assert_eq!(page.start(&mut document,&mut forms,&[]).errors,0,"{}",page.report());
    let result=page.console_eval(&mut document,&mut forms,r#"
var source=new MediaSource();
if(!(source instanceof MediaSource)||source.readyState!=='closed'||Object.prototype.toString.call(source)!=='[object MediaSource]')throw 'identity';
if(MediaSource.isTypeSupported('video/mp4; codecs="avc1.42E01E"')!==false||MediaSource.isTypeSupported('audio/mp4; codecs="mp4a.40.2"')!==false||MediaSource.isTypeSupported('video/webm; codecs="vp9"')!==false)throw 'codec';
var errors=0;
try{MediaSource()}catch(e){if(e instanceof TypeError)errors++}
try{Object.getOwnPropertyDescriptor(MediaSource.prototype,'readyState').get.call({})}catch(e){if(e instanceof TypeError)errors++}
try{source.addSourceBuffer('video/mp4; codecs="avc1.42E01E"')}catch(e){if(e.name==='NotSupportedError')errors++}
try{source.endOfStream()}catch(e){if(e.name==='InvalidStateError')errors++}
if(errors!==4)throw 'guards '+errors;
"#);
    assert_eq!(result.errors,0,"{}",page.report());
}

#[test]
fn media_source_object_urls_are_unique_revokeable_and_origin_bound() {
    let mut document=html::parse("<html><body><video></video></body></html>");
    document.scripting_enabled=true;
    let mut forms=Forms::new(&document);
    let mut page=Page::for_test();
    let location=crate::navigation::address("https://example.test/watch",&crate::navigation::Location::home()).unwrap();
    page.set_location(&location);
    page.set_resource_base(&location);
    assert_eq!(page.start(&mut document,&mut forms,&[]).errors,0,"{}",page.report());
    let result=page.console_eval(&mut document,&mut forms,r#"
var source=new MediaSource(), first=URL.createObjectURL(source), second=URL.createObjectURL(source);
if(first===second||!first.startsWith('blob:https://example.test/')||!second.startsWith('blob:https://example.test/'))throw 'unique origin';
if(source.readyState!=='closed'||URL.revokeObjectURL(first)!==undefined||URL.revokeObjectURL(first)!==undefined||source.readyState!=='closed')throw 'revoke';
var refused=false;try{URL.createObjectURL({})}catch(e){refused=e instanceof TypeError}if(!refused)throw 'brand';
"#);
    assert_eq!(result.errors,0,"{}",page.report());
}
