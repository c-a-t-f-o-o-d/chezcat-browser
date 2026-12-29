//! Boxes with logical sizes and sides on a page that scripts change.
use super::*;

const PAGE: &str = "<!doctype html><html><head><title>-</title><style>body{margin:0}#o{position:relative;width:300px;height:200px}\
    #t{position:absolute;inline-size:50px;block-size:20px;inset-inline-start:10px;inset-block:5px auto;border-inline-start:4px solid red;padding-inline:3px 6px}\
    #b{display:block;inline-size:60px;block-size:30px;margin:0;padding:0;box-sizing:border-box}</style></head><body>\
    <button id=b type=button>x</button><div id=o><div id=t></div></div><script>\
    var at=function(id){return document.getElementById(id)},o=at('o'),t=at('t'),s=t.style,steps=0;\
    function show(word){var r=t.getBoundingClientRect(),p=o.getBoundingClientRect();document.title=word+' '+[r.left-p.left,r.top-p.top,r.width,r.height]}\
    at('b').addEventListener('click',function(){steps++;setTimeout(function(){var more='';\
      if(steps==1)o.setAttribute('dir','rtl');\
      if(steps==2){s.insetInline='auto 30px';more=[s.insetInlineStart,s.getPropertyValue('inset-inline-end'),CSS.supports('inset-inline','1px 2px')]}\
      if(steps==3)s.left='7px';\
      if(steps==4){s.insetInlineEnd='40px';s.inlineSize='80px';s.blockSize='nonsense';more=s.blockSize}\
      if(steps==5){s.left='9px';more=s.insetInlineEnd}\
      if(steps==6){s.insetInline='';more=[s.insetInlineEnd,s.left,s.length]}\
      show('step '+steps+' '+more)},0)});\
    window.onload=function(){show('widths')}</script></body></html>";

#[test]
fn a_page_changes_logical_sizes_and_sides() {
    in_both(|app| {
        let server = Server::new(|path, port| match path { "/page" => html("", PAGE), _ => small(path, port) });
        assert_eq!(title(app, |app| app.navigate_location(at(&server, "/page"), true)), "widths 10,5,63,20");
        for wanted in ["step 1 227,5,63,20", "step 2 auto,30px,true 30,5,63,20", "step 3 7,5,63,20", "step 4 40,5,93,20", "step 5 40px 9,5,93,20", "step 6 ,9px,2 197,5,93,20"] {
            app.draw();
            let top = app.content_top();
            app.pointer_down(10, top + 10, false); app.pointer_up(10, top + 10);
            wait(app, |app| app.document.title.starts_with(&wanted[..7]));
            assert_eq!(app.document.title, wanted);
        }
    });
}
