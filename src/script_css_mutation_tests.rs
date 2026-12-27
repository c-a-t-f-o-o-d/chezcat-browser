//! Style text is kept as written, and only its supported declarations apply.
use super::*;
fn fixture() -> (Document, Forms, Page) {
    let mut d = crate::html::parse("<html><body><div id=host></div><svg><rect id=shape width=9 height=9></rect></svg><p id=p>Text</p></body></html>");
    d.scripting_enabled = true;
    let mut f = Forms::new(&d);
    let mut p = Page::with_limits(crate::javascript::limits::BROWSER);
    assert_eq!(p.start(&mut d, &mut f, &[]).errors, 0);
    (d, f, p)
}
fn run(d: &mut Document, f: &mut Forms, p: &mut Page, s: &str) {
    let o = p.console_eval(d, f, s);
    assert_eq!(o.errors, 0, "{s}\n{}", p.report());
}

#[test]
fn svg_clip_path_style_text_never_ends_the_script() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d, &mut f, &mut p, r#"
var shape=document.getElementById('shape'),host=document.getElementById('host'),text='clip-path:url(#x);color:red';
shape.setAttribute('style',text);
if(shape.getAttribute('style')!==text||shape.style.color!=='red')throw 'attribute';
var copy=shape.cloneNode(true);if(copy.getAttribute('style')!==text||copy.style.color!=='red')throw 'clone';
shape.parentNode.appendChild(copy);if(!copy.isConnected||copy.getAttribute('style')!==text)throw 'connected clone';
shape.style.clipPath='url(#y)';shape.style.setProperty('clip-path','url(#y)');
if(shape.style.color!=='red')throw 'property write keeps the others';
host.innerHTML='<p style="'+text+'">Inner</p>';
if(host.firstChild.getAttribute('style')!==text||host.firstChild.style.color!=='red')throw 'parsed text';
var template=document.createElement('template');template.innerHTML='<p style="'+text+'">Held</p>';
host.appendChild(template.content);
if(host.lastChild.getAttribute('style')!==text||host.lastChild.style.color!=='red')throw 'template';
var other=new Document(),made=other.createElementNS('http://www.w3.org/2000/svg','rect');made.setAttribute('style',text);
var brought=document.importNode(made,true);shape.parentNode.appendChild(brought);
if(brought.getAttribute('style')!==text||brought.ownerDocument!==document)throw 'import';
"#);
    assert!(p.take_image_changes().2.is_empty());
    assert!(p.take_dynamic_stylesheets().is_empty());
}

#[test]
fn ignored_style_values_leave_the_attribute_and_its_observers_alone() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d, &mut f, &mut p, r#"
var node=document.getElementById('p'),style=node.style,watch=new MutationObserver(function(){});
style.color='red';style.width='4px';watch.observe(node,{attributes:true});var before=node.getAttribute('style');
for(var pair of [['width','url(never)'],['width','9px;color:blue'],['color','red !important'],['background','url(op en)'],['background','red;color:blue'],['background','red !important'],['font','nonsense'],['transform','rotateX(10deg)'],['background-image','linear-gradient(red,blue)']]){
    style.setProperty(pair[0],pair[1]);
    if(node.getAttribute('style')!==before||watch.takeRecords().length)throw 'ignored '+pair;
}
style.setProperty('width','9px','urgent');if(node.getAttribute('style')!==before)throw 'unknown priority';
"#);
}

#[test]
fn background_shorthand_is_kept_whole_and_removed() {
    let (mut d, mut f, mut p) = fixture();
    run(&mut d, &mut f, &mut p, r#"
var node=document.getElementById('p'),style=node.style;
for(var value of ['red','none','url(Kept.PPM) no-repeat','#123456 url("a;b!c.ppm") left top']){
    style.background=value;if(style.background!==value||style.getPropertyValue('background')!==value)throw 'shorthand '+value+' '+style.background;
}
style.background='';if(style.background!==''||node.getAttribute('style')!==null&&node.getAttribute('style')!=='')throw 'removal';
node.setAttribute('style','width:9px!important!important;color:red');
if(style.width!==''||style.color!=='red'||style.cssText!=='color: red;')throw 'a second priority makes the declaration invalid';
"#);
    let node = (0..d.nodes.len()).find(|&n| d.attr(n, "id") == Some("p")).unwrap();
    run(&mut d, &mut f, &mut p, "style.background='#123456';");
    assert_eq!(crate::css::compute(&d, &HashMap::new())[node].background, Some(0x123456));
}
